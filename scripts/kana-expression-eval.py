#!/usr/bin/env python3
"""Freeze an evaluation set for taps on the first token of a kana-written dictionary expression (kana-expression-v1).

The analyzer cuts some expressions into short units: なんでもない is なん/で/も/ない and いつも is いつ/も for Sudachi,
while the dictionary has 何でもない and 何時も. A tap on the first kana should give the whole expression; the same kana
inside other words (この+みせ for このみ, ところ+が) should not. UD units keep いつ|も and その|まま apart, so they
cannot label this class; the labels here come from language models and are not a manual review.

Two stages, run in order:

  candidates  Builds the expression pool from the dictionary and the frequency list, the queue of Tatoeba sentences
              that contain an expression in kana, and the list of expressions given to the sentence generator.
              The pool needs the Sudachi split of each reading, taken from `jpdict analyze`.
  freeze      Reads the model labels written next to the queues and writes one EvalDataset JSONL per dictionary.

Labels (files the models write into the output directory, between the stages):
  generated.jsonl          model-written sentences: {id, reading, headword, role: expression|split|skip, sentence}
  generated-verify.jsonl   blind check by another model: {vid, sentence, reading, label: whole|split|unnatural}
  tatoeba-labels-a.jsonl   first labeler of the Tatoeba queue: {qid, label: whole|split|unclear}
  tatoeba-labels-b.jsonl   second labeler, another model

A case is kept only when every label of it agrees. The labels name one headword; every Kolobok row of the same JMdict
sequence and reading (様にする, ようにする) is accepted or forbidden with it. The script never calls the lookup code.
"""

import argparse
import bz2
import hashlib
import importlib.util
import json
import re
import subprocess
import zipfile
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("ud_fresh_eval", HERE / "ud-fresh-eval.py")
fresh = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(fresh)

SALT = "kana-expression-v1"
MAX_RANK = 15000
READING_CHARS = (3, 8)
# First token of the expression: the word classes that the expression rule may extend. 接頭辞 is left out: alone, a
# reading such as おきる splits into お/きる, which says nothing about a sentence.
FIRST_POS = ("代名詞", "名詞", "連体詞", "副詞", "形状詞", "感動詞")
GENERATED = {"frequent": (3000, 80), "rare": (MAX_RANK, 40)}
TATOEBA_PER_READING = 2
TATOEBA_CASES = 600
TATOEBA_MAX_CHARS = 60
ANALYZE_CHUNK = 1000
USAGE_GENERATED = "model-written sentences; dictionary row identifiers only"
USAGE_TATOEBA = "CC BY 2.0 FR; Tatoeba sentence and its author; dictionary row identifiers only"
REVIEWER = "language_model_agreement_no_manual_review"


def is_hiragana(text):
    return all("ぁ" <= c <= "ゖ" for c in text)


def has_kanji(text):
    return any("一" <= c <= "鿿" or c in "々〆" for c in text)


def key(*parts):
    return hashlib.sha256(":".join([SALT, *map(str, parts)]).encode()).hexdigest()


def frequency_ranks(path):
    import zipfile
    ranks = {}
    with zipfile.ZipFile(path) as archive:
        for name in sorted(n for n in archive.namelist() if n.startswith("term_meta_bank_")):
            for term, mode, data in json.loads(archive.read(name)):
                if mode != "freq":
                    continue
                reading = data.get("reading", term) if isinstance(data, dict) else term
                value = data.get("frequency", data) if isinstance(data, dict) else data
                value = value.get("value") if isinstance(value, dict) else value
                if isinstance(value, (int, float)):
                    pair = (term, reading)
                    ranks[pair] = min(ranks.get(pair, value), value)
    return ranks


def splits(jpdict, system_dic, readings):
    """Sudachi tokens of every reading analyzed alone; readings are joined with 。 in chunks under the input limit."""
    result = {}
    for start in range(0, len(readings), ANALYZE_CHUNK):
        chunk = readings[start:start + ANALYZE_CHUNK]
        out = subprocess.run([jpdict, "--format", "json", "analyze", "-q", system_dic, "。".join(chunk)],
                             capture_output=True, text=True, check=True).stdout
        tokens, index, current = json.loads(out)["result"]["tokens"], 0, []
        for token in tokens + [{"surface": "。"}]:
            if token["surface"] == "。":
                if index < len(chunk):
                    result[chunk[index]] = current
                index, current = index + 1, []
            else:
                current.append(token)
    return result


def candidates(args, root):
    by_pair = fresh.load_zip(root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip")[1]
    ranks = frequency_ranks(root / "jiten_freq_global.zip")
    pairs = {}
    for term, reading in by_pair:
        if (reading and term != reading and is_hiragana(reading) and has_kanji(term)
                and any("ぁ" <= c <= "ゖ" for c in term)
                and READING_CHARS[0] <= len(reading) <= READING_CHARS[1] and (term, reading) in ranks
                and ranks[(term, reading)] <= MAX_RANK):
            pairs[(term, reading)] = ranks[(term, reading)]
    tokens = splits(args.jpdict, args.system_dic, sorted({reading for _, reading in pairs}))
    pool = []
    for (term, reading), rank in sorted(pairs.items(), key=lambda item: (item[1], item[0])):
        split = tokens.get(reading, [])
        if len(split) < 2 or "".join(t["surface"] for t in split) != reading or split[0]["pos"][0] not in FIRST_POS:
            continue
        pool.append({"headword": term, "reading": reading, "jiten_rank": rank,
                     "sudachi_split": "/".join(t["surface"] for t in split), "first_pos": split[0]["pos"][0]})
    excluded = set(json.loads((args.output / "excluded-headwords.json").read_text()))
    by_reading = {}
    for item in pool:
        if item["headword"] not in excluded:
            by_reading.setdefault(item["reading"], item)
    unique = list(by_reading.values())
    generated, low = [], 0
    for high, count in GENERATED.values():
        band = [item for item in unique if low < item["jiten_rank"] <= high]
        step = len(band) / count
        generated += [band[int(i * step)] for i in range(min(count, len(band)))]
        low = high
    generated = [{"id": f"x{i:03d}", **item} for i, item in enumerate(generated, 1)]

    known = fresh.known_texts(root / "docs/datasets")
    queue, seen = defaultdict(list), set()
    tatoeba = root / "docs/datasets/context-holdout-sources/raw/tatoeba/jpn_sentences_detailed.tsv.bz2"
    readings = sorted(by_reading, key=len, reverse=True)
    with bz2.open(tatoeba, "rt", encoding="utf-8") as lines:
        for number, line in enumerate(lines, 1):
            # Lines 7, 67, 127… are the sample read while the rule was written; they stay out.
            if number % 60 == 7:
                continue
            fields = line.rstrip("\n").split("\t")
            if len(fields) < 4 or len(fields[2]) > TATOEBA_MAX_CHARS or fields[2] in known:
                continue
            for reading in readings:
                if fields[2].count(reading) == 1:
                    queue[reading].append({"tatoeba_id": fields[0], "author": fields[3], "sentence": fields[2]})
    chosen = []
    for reading, found in queue.items():
        found.sort(key=lambda s: key(reading, s["tatoeba_id"]))
        chosen += [{"reading": reading, "headword": by_reading[reading]["headword"], **s}
                   for s in found[:TATOEBA_PER_READING]]
    chosen.sort(key=lambda c: key(c["reading"], c["tatoeba_id"]))
    picked = []
    for item in chosen:
        if item["tatoeba_id"] not in seen and len(picked) < TATOEBA_CASES:
            seen.add(item["tatoeba_id"])
            picked.append(item)
    picked = [{"qid": f"t{i:03d}", **item} for i, item in enumerate(picked, 1)]

    (args.output / "pool.json").write_text(json.dumps(pool, ensure_ascii=False, indent=1) + "\n")
    (args.output / "generation-input.json").write_text(json.dumps(generated, ensure_ascii=False, indent=1) + "\n")
    with open(args.output / "tatoeba-queue.jsonl", "w") as f:
        for item in picked:
            f.write(json.dumps(item, ensure_ascii=False) + "\n")
    print(f"pool {len(pool)}, unique readings {len(unique)}, generation {len(generated)}, tatoeba {len(picked)}")


def read_jsonl(path):
    return [json.loads(line) for line in Path(path).read_text().splitlines() if line.strip()]


def sequence_groups(path):
    """Rows of each positive JMdict sequence by (bank, row). One sequence is one entry in several spellings (様にする and
    ようにする), so any of them answers a tap; the labelers name only one. Rows without a sequence (0, NYARS) or with
    the negative ids Kolobok gives its own entries stay alone."""
    by_row, groups = {}, defaultdict(list)
    with zipfile.ZipFile(path) as archive:
        banks = (n for n in archive.namelist() if re.fullmatch(r"term_bank_[1-9][0-9]*\.json", n))
        for bank in banks:
            for number, row in enumerate(json.loads(archive.read(bank)), 1):
                sequence = row[6] if len(row) > 6 and isinstance(row[6], int) and row[6] > 0 else None
                if sequence:
                    entry = {"bank": int(bank[10:-5]), "row": number, "term": row[0], "reading": row[1] or ""}
                    by_row[(entry["bank"], number)] = sequence
                    groups[sequence].append(entry)
    return by_row, groups


def spellings(rows, reading, by_row, groups):
    """The given rows plus every row of their sequences with the same kana reading, in dictionary order."""
    sequences = {by_row.get((r["bank"], r["row"])) for r in rows} - {None}
    found = {(r["bank"], r["row"]): r for r in rows}
    for sequence in sequences:
        for r in groups[sequence]:
            if fresh.hira(r["reading"] or r["term"]) == reading:
                found.setdefault((r["bank"], r["row"]), r)
    return sorted(found.values(), key=lambda r: (r["bank"], r["row"]))


def apply_review(case, change, text, by_pair, groups):
    """Applies one decision of review.json to a whole case: the entries of each accepted headword (with the other
    spellings of its sequence) and the span it covers join the labels, or replace them. The span is the occurrence of
    the given text that covers the tap. A headword the dictionary lacks adds nothing, so NYARS keeps its labels; a
    replacement still sets the span, lemma and reading, as for other NYARS cases without an entry."""
    byte = lambda index: len(text[:index].encode())
    tap = case["position"]
    if change["replace"]:
        case.update({"accepted_spans": [], "accepted_lemmas": [], "accepted_readings": [], "accepted_entries": []})
    for accept in change["accept"]:
        entries = spellings(by_pair.get((accept["headword"], accept["reading"]), []), accept["reading"], *groups)
        if not entries and not change["replace"]:
            continue
        starts = [i for i in range(len(text)) if text.startswith(accept["span"], i)]
        spans = [[byte(i), byte(i + len(accept["span"]))] for i in starts]
        span = next(s for s in spans if s[0] <= tap < s[1])
        if span not in case["accepted_spans"]:
            case["accepted_spans"].append(span)
        for row in entries:
            entry = {k: row[k] for k in ("bank", "row", "term", "reading")}
            if entry not in case["accepted_entries"]:
                case["accepted_entries"].append(entry)
        case["accepted_lemmas"] = list(dict.fromkeys([*case["accepted_lemmas"], accept["headword"],
                                                      *(r["term"] for r in entries)]))
        case["accepted_readings"] = list(dict.fromkeys([*case["accepted_readings"], accept["reading"]]))
    case["reviewer"] = f"{case['reviewer']}+{change['reviewer']}"
    case["phenomena"].append("label_review")


def freeze(args, root):
    out = args.output
    zips = {"kolobok": root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip", "nyars": root / "nyars_yomitan_20261021.zip"}
    loaded = {name: fresh.load_zip(path) for name, path in zips.items()}
    grouped = {name: sequence_groups(path) for name, path in zips.items()}
    items = []
    verify = {(v["sentence"], v["reading"]): v for v in read_jsonl(out / "generated-verify.jsonl")}
    generated = [g for g in read_jsonl(out / "generated.jsonl")
                 if g["role"] != "skip" and g.get("sentence") and g["sentence"].count(g["reading"]) == 1]
    unverified = 0
    for g in generated:
        want = "whole" if g["role"] == "expression" else "split"
        check = verify.get((g["sentence"], g["reading"]), {})
        vid = check.get("vid")
        if check.get("label") != want:
            unverified += 1
        else:
            items.append({"source": "generated", "ref": f"{SALT}:generated:{vid}:{g['id']}", "doc": f"generated:{g['id']}",
                          "text": g["sentence"], "reading": g["reading"], "headword": g["headword"], "label": want,
                          "usage": USAGE_GENERATED})
    a = {r["qid"]: r["label"] for r in read_jsonl(out / "tatoeba-labels-a.jsonl")}
    b = {r["qid"]: r["label"] for r in read_jsonl(out / "tatoeba-labels-b.jsonl")}
    disagreed = 0
    for q in read_jsonl(out / "tatoeba-queue.jsonl"):
        label = a.get(q["qid"])
        if label not in ("whole", "split") or b.get(q["qid"]) != label:
            disagreed += 1
            continue
        items.append({"source": "tatoeba", "ref": f"Tatoeba:{q['tatoeba_id']}:{q['author']}", "doc": f"tatoeba:{q['tatoeba_id']}",
                      "text": q["sentence"], "reading": q["reading"], "headword": q["headword"], "label": label,
                      "usage": USAGE_TATOEBA})
    items.sort(key=lambda item: key(item["ref"]))
    review = {c["ref"]: c for c in json.loads((out / "review.json").read_text())["cases"]}
    missing = set(review) - {item["ref"] for item in items}
    if missing:
        raise SystemExit(f"review.json names cases that are not in the set: {sorted(missing)}")
    written = {}
    for dictionary, (snapshot, by_pair, _, _) in loaded.items():
        cases = []
        for number, item in enumerate(items, 1):
            text, start = item["text"], item["text"].index(item["reading"])
            byte = lambda index: len(text[:index].encode())
            whole = [byte(start), byte(start + len(item["reading"]))]
            entries = spellings(by_pair.get((item["headword"], item["reading"]), []), item["reading"],
                                *grouped[dictionary])
            lemmas = list(dict.fromkeys([item["headword"], *(r["term"] for r in entries)]))
            case = {
                "id": f"kana-{number:04d}", "document_id": item["doc"],
                # The evaluator knows a fixed list of domains; the source goes into phenomena.
                "domain": "prose" if item["label"] == "whole" else "negative", "split": "held_out",
                "source_text": text, "position": byte(start), "offset_unit": "utf8_bytes",
                "dictionary_snapshot": snapshot, "phenomena": ["kana_expression", item["label"], item["source"]],
                "annotation_status": "verified", "reviewer": REVIEWER, "source_ref": item["ref"],
                "usage_terms": item["usage"],
            }
            if item["label"] == "whole":
                case.update({"accepted_spans": [whole], "accepted_lemmas": lemmas,
                             "accepted_readings": [item["reading"]],
                             "accepted_entries": [{k: r[k] for k in ("bank", "row", "term", "reading")} for r in entries],
                             "forbidden_spans": [], "forbidden_lemmas": []})
            else:
                # The answer is some shorter word at the tap; the expression over the whole kana is forbidden.
                case.update({"accepted_spans": [], "accepted_lemmas": [], "accepted_readings": [], "accepted_entries": [],
                             "forbidden_spans": [whole], "forbidden_lemmas": lemmas})
            change = review.get(item["ref"])
            if change and item["label"] == "whole":
                apply_review(case, change, text, by_pair, grouped[dictionary])
            cases.append(case)
        path = out / f"kana-{dictionary}.jsonl"
        path.write_text("".join(json.dumps(case, ensure_ascii=False) + "\n" for case in cases))
        written[path.name] = {"sha256": fresh.sha(path), "cases": len(cases),
                              "whole": sum(item["label"] == "whole" for item in items),
                              "whole_with_entry": sum(1 for c in cases if c["accepted_entries"]),
                              "split": sum(item["label"] == "split" for item in items)}
    protocol = json.loads((out / "protocol.json").read_text()) if (out / "protocol.json").exists() else {}
    protocol.update({
        "frozen": {"items": len(items), "generated": sum(i["source"] == "generated" for i in items),
                   "tatoeba": sum(i["source"] == "tatoeba" for i in items), "tatoeba_disagreed_or_unclear": disagreed,
                   "generated_rejected_by_check": unverified},
        "files": written,
        "inputs": {name: fresh.sha(out / name) for name in (
            "pool.json", "generation-input.json", "generation-input-v0.json", "generated.jsonl", "generated-verify.jsonl", "tatoeba-queue.jsonl",
            "tatoeba-labels-a.jsonl", "tatoeba-labels-b.jsonl", "excluded-headwords.json", "review.json")},
        "sources": {name: {"path": str(path), "sha256": fresh.sha(path)} for name, path in zips.items()},
    })
    (out / "protocol.json").write_text(json.dumps(protocol, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps(written, ensure_ascii=False))


def main():
    root = HERE.parents[1]
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("stage", choices=("candidates", "freeze"))
    parser.add_argument("--output", type=Path, default=root / "jp-dictionary/docs/evaluation/horizon-3/kana-expression-v1")
    parser.add_argument("--jpdict", default=str(root / "jp-dictionary/target/release/jpdict"))
    parser.add_argument("--system-dic", help="SudachiDict small system.dic for the candidates stage")
    args = parser.parse_args()
    if args.stage == "candidates":
        if not args.system_dic:
            parser.error("candidates needs --system-dic")
        if (args.output / "pool.json").exists():
            parser.error("the candidates already exist; frozen sets are never overwritten")
        candidates(args, root)
    else:
        if any((args.output / f"kana-{name}.jsonl").exists() for name in ("kolobok", "nyars")):
            parser.error("the set is already frozen; frozen sets are never overwritten")
        freeze(args, root)


if __name__ == "__main__":
    main()
