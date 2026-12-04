#!/usr/bin/env python3
"""Freeze rendaku-v3, a held-out set for the 連濁 (rendaku) policy, from Tatoeba Japanese sentences.

v1 (UD GSD train, PUD) tuned the policy and v2 (GSD dev, test) has only 2 positive cases, so neither can decide whether
the policy enters a reader profile. Tatoeba was never read for rendaku. The reference is SudachiDict core (Mode C), an
automatic label and not a manual review. The analysis comes from `tachibana analyze` (sudachi-rs, Mode C, the primary
split of the reader); the script never calls the lookup code.

The gate is the one of ud-rendaku-eval.py: a token of two or more kana that starts with a voiced kana and directly
follows a kanji, a katakana or ー.
  positive  the reading of the token's normalized form, tokenized alone, equals the token with its first kana unvoiced:
            ガニ → 蟹 → かに, ごろ → 頃 → ころ.
  control   any other qualifying token (です, だけ, ぶり): the policy must not change its answer.

Run it from the repository root after `cargo build --release -p tachibana-cli --features sudachi --locked`:
  python3 -I scripts/tatoeba-rendaku-eval.py --system-dic <sudachidict_core system.dic>
"""

import argparse
import bz2
import hashlib
import importlib.util
import json
import subprocess
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("ud_rendaku_eval", HERE / "ud-rendaku-eval.py")
rendaku = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(rendaku)
fresh = rendaku.fresh

VERSION = "v3"
LIMITS = {"positive": 150, "control": 150}
USAGE = "CC BY 2.0 FR; Tatoeba sentence text; dictionary row identifiers only"
REVIEWER = "sudachidict_core_alignment_no_manual_review"
CHUNK = 400


class Token:
    """One analyzer token with character offsets inside its line."""

    def __init__(self, raw, begin, end):
        self.surface, self.normalized, self.reading = raw["surface"], raw["normalized"], raw["reading"]
        self.pos = raw["pos"]
        self.begin, self.end = begin, end


def analyze(binary, system_dic, lines):
    """Tokens of each line; the lines are analyzed together, separated by newlines."""
    text = "\n".join(lines)
    output = subprocess.run(
        [str(binary), "-q", "--format", "json", "analyze", str(system_dic), text],
        check=True, capture_output=True, text=True,
    ).stdout
    raw = json.loads(output)["result"]["tokens"]
    data = text.encode()
    starts, offset = [], 0
    for line in lines:
        starts.append(offset)
        offset += len(line.encode()) + 1
    result, index = [[] for _ in lines], 0
    for token in raw:
        begin, end = token["span"]["utf8"]["start"], token["span"]["utf8"]["end"]
        while index + 1 < len(starts) and starts[index + 1] <= begin:
            index += 1
        base = starts[index]
        if end > base + len(lines[index].encode()):
            continue
        line = lines[index]
        prefix = len(data[base:begin].decode())
        result[index].append(Token(token, prefix, prefix + len(data[begin:end].decode())))
    return result


def analyze_all(binary, system_dic, lines):
    chunks = [lines[i:i + CHUNK] for i in range(0, len(lines), CHUNK)]
    with ThreadPoolExecutor(max_workers=4) as pool:
        parts = pool.map(lambda chunk: analyze(binary, system_dic, chunk), chunks)
    return [tokens for part in parts for tokens in part]


def main():
    root = HERE.parents[1]
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=HERE.parent / f"docs/evaluation/horizon-3/rendaku-{VERSION}")
    parser.add_argument("--system-dic", type=Path, required=True, help="SudachiDict core system.dic")
    parser.add_argument("--binary", type=Path, default=HERE.parent / "target/release/tachibana")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("output exists; frozen sets are never overwritten")
    source = root / "docs/datasets/context-holdout-sources/raw/tatoeba/jpn_sentences_detailed.tsv.bz2"
    zips = {
        "kolobok": root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip",
        "nyars": root / "nyars_yomitan_20261021.zip",
    }
    dictionaries = {name: fresh.load_zip(path) for name, path in zips.items()}
    snapshots = {name: data[0] for name, data in dictionaries.items()}
    pairs = {name: data[1] for name, data in dictionaries.items()}
    excluded = fresh.known_texts(root / "docs/datasets") | fresh.known_texts(HERE.parent / "docs/evaluation")
    skipped, sentences, seen = Counter(), [], set()
    with bz2.open(source, "rt", encoding="utf-8") as lines:
        for line in lines:
            fields = line.rstrip("\n").split("\t")
            if len(fields) < 3 or fields[1] != "jpn" or "\n" in fields[2] or fields[2] in seen:
                continue
            seen.add(fields[2])
            if fields[2] in excluded:
                skipped["seen_in_earlier_dataset"] += 1
                continue
            sentences.append((fields[0], fields[2]))
    analyses = analyze_all(args.binary, args.system_dic, [text for _, text in sentences])

    candidates = []
    for (sid, text), morphemes in zip(sentences, analyses):
        for i, m in enumerate(morphemes):
            form, start = m.surface, m.begin
            if len(form) < 2 or not all(rendaku.is_kana(ch) for ch in form) or rendaku.devoice(form) is None:
                continue
            if i == 0 or morphemes[i - 1].end != start:
                continue
            if not rendaku.is_gate_before(text[start - 1]):
                skipped["hiragana_or_other_before"] += 1
                continue
            candidates.append((sid, text, morphemes, i))
    # The reading of a normalized form (蟹 for ガニ) is the reading of that form analyzed alone.
    forms = sorted({morphemes[i].normalized for _, _, morphemes, i in candidates})
    readings = {
        form: fresh.hira("".join(t.reading for t in tokens))
        for form, tokens in zip(forms, analyze_all(args.binary, args.system_dic, forms))
    }

    pool = defaultdict(list)
    if True:
        for sid, text, morphemes, i in candidates:
            doc = f"tatoeba:{sid}"
            if True:
                m = morphemes[i]
                form, start, end = m.surface, m.begin, m.end
                lemma = m.normalized
                reading = readings[lemma]
                category = "positive" if reading == rendaku.devoice(form) else "control"
                lemmas = [lemma]
                if category == "positive":
                    as_written = rendaku.devoice(form)
                    lemmas.append(
                        "".join(chr(ord(c) + 96) if "ぁ" <= c <= "ゖ" else c for c in as_written)
                        if "ァ" <= form[0] <= "ヶ" else as_written
                    )
                pos = m.pos
                spans = [[len(text[:start].encode()), len(text[:end].encode())]]
                if category == "control" and pos[0] in ("動詞", "形容詞"):
                    ends = [end]
                    for u in morphemes[i + 1:]:
                        if u.begin != ends[-1] or not (
                            u.pos[0] == "助動詞" or (u.pos[1] == "接続助詞" and u.surface in ("て", "で"))
                        ):
                            break
                        ends.append(u.end)
                    spans = [[len(text[:start].encode()), len(text[:e].encode())] for e in ends]
                key = hashlib.sha256(f"horizon3-rendaku-{VERSION}:{category}:{doc}:{i}".encode()).hexdigest()
                pool[category].append({
                    "key": key, "doc": doc, "text": text, "start": start, "lemma": lemma, "lemmas": lemmas,
                    "reading": reading, "spans": spans, "pos": pos[0], "form": form, "ref": f"Tatoeba:{sid}:m{i}",
                })

    selected = {}
    for category, limit in LIMITS.items():
        chosen, docs, lemmas = [], set(), set()
        for item in sorted(pool[category], key=lambda c: c["key"]):
            if item["doc"] in docs or item["lemma"] in lemmas:
                continue
            docs.add(item["doc"])
            lemmas.add(item["lemma"])
            chosen.append(item)
            if len(chosen) == limit:
                break
        selected[category] = chosen

    args.output.mkdir(parents=True)
    written = {}
    for name, snapshot in snapshots.items():
        for category, items in selected.items():
            cases = []
            for number, item in enumerate(items, 1):
                entries, accepted = [], []
                for lemma in item["lemmas"]:
                    rows = pairs[name].get((lemma, item["reading"]), [])
                    if rows:
                        accepted.append(lemma)
                    entries += rows
                cases.append({
                    "id": f"h3d{VERSION}-{category}-{number:04d}", "document_id": item["doc"], "domain": "prose",
                    "split": "held_out", "source_text": item["text"],
                    "position": len(item["text"][:item["start"]].encode()), "offset_unit": "utf8_bytes",
                    "dictionary_snapshot": snapshot,
                    "phenomena": ["rendaku" if category == "positive" else "voiced_start_control", item["pos"]],
                    "annotation_status": "verified", "reviewer": REVIEWER, "source_ref": item["ref"],
                    "usage_terms": USAGE, "accepted_spans": item["spans"],
                    "accepted_lemmas": accepted or [item["lemma"]], "accepted_readings": [item["reading"]],
                    "accepted_entries": entries, "forbidden_spans": [], "forbidden_lemmas": [],
                })
            path = args.output / f"{category}-{name}.jsonl"
            path.write_text("".join(json.dumps(case, ensure_ascii=False) + "\n" for case in cases))
            written[path.name] = {
                "sha256": fresh.sha(path), "cases": len(cases),
                "with_dictionary_entry": sum(1 for case in cases if case["accepted_entries"]),
            }
    protocol = {
        "status": "frozen before the first evaluation of the rendaku policy on this set; labels are an automatic "
                  "SudachiDict core (Mode C) analysis, not a manual review",
        "selection": f"SHA-256 of 'horizon3-rendaku-{VERSION}:<category>:<document>:<token index>', ascending; one case "
                     "per document and per normalized form; lookup outputs unused",
        "limits": LIMITS,
        "pool": {category: len(items) for category, items in pool.items()},
        "selected": {category: len(items) for category, items in selected.items()},
        "positive_lemmas": [f"{item['form']}→{item['lemma']}" for item in selected["positive"]],
        "skipped": dict(skipped),
        "sources": {
            name: {"path": str(path), "sha256": fresh.sha(path)}
            for name, path in {"tatoeba": source, "sudachidict_core": args.system_dic, **zips}.items()
        },
        "files": written,
    }
    (args.output / "protocol.json").write_text(json.dumps(protocol, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({k: protocol[k] for k in ("pool", "selected", "skipped", "files")}, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
