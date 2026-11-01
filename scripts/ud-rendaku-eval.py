#!/usr/bin/env python3
"""Freeze an evaluation set for the 連濁 (rendaku) policy from UD Japanese GSD (train) and PUD (test).

The reference is the UD conversion (UniDic lemma and lemma reading), an automatic label and not a manual review.
The script never calls the lookup code, and it is written and run before the policy is evaluated on this set.

A token qualifies when it has two or more kana, starts with a voiced kana, directly follows the previous token, and
the character before it is a kanji, a katakana or ー (the gate of the policy; hiragana before it is a particle).
  positive  the UniDic lemma reading equals the token with its first kana unvoiced: ガキ/かき, ごろ/ころ.
  control   any other qualifying token (です, だけ, ぶり): the policy must not change its answer.
Counts of qualifying tokens excluded by the hiragana gate are recorded in protocol.json.

v1 reads GSD train and PUD test. The policy was adjusted after v1 controls showed span extension, so v1 is a tuning
set; v2 reads GSD dev and test, which v1 never saw, and is the confirmation set.
"""

import argparse
import hashlib
import importlib.util
import json
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("ud_fresh_eval", HERE / "ud-fresh-eval.py")
fresh = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(fresh)

VOICED = "がぎぐげござじずぜぞだぢづでどばびぶべぼ"
UNVOICED = "かきくけこさしすせそたちつてとはひふへほ"
LIMITS = {"positive": 150, "control": 150}
USAGE = "CC BY-SA; UD Japanese GSD/PUD authors; dictionary row identifiers only"
REVIEWER = "ud_unidic_alignment_no_manual_review"


def is_kana(ch):
    return "ぁ" <= ch <= "ゖ" or "ァ" <= ch <= "ヶ" or ch == "ー"


def is_gate_before(ch):
    return "㐀" <= ch <= "䶿" or "一" <= ch <= "鿿" or "ァ" <= ch <= "ヶ" or ch == "ー"


def devoice(text):
    hira = fresh.hira(text)
    index = VOICED.find(hira[0])
    return None if index < 0 else UNVOICED[index] + hira[1:]


def main():
    root = HERE.parents[1]
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", choices=["v1", "v2"], default="v1")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    version = args.version
    if args.output is None:
        args.output = root / f"jp-dictionary/docs/evaluation/horizon-3/rendaku-{version}"
    if args.output.exists():
        parser.error("output exists; frozen sets are never overwritten")
    gsd = root / "docs/datasets/UD_Japanese-GSD"
    sources = (
        {
            "gsd": gsd / "ja_gsd-ud-train.conllu",
            "pud": root / "docs/datasets/context-holdout-sources/raw/pud/ja_pud-ud-test.conllu",
        }
        if version == "v1"
        else {"gsd-dev": gsd / "ja_gsd-ud-dev.conllu", "gsd-test": gsd / "ja_gsd-ud-test.conllu"}
    )
    zips = {
        "kolobok": root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip",
        "nyars": root / "nyars_yomitan_20261021.zip",
    }
    dictionaries = {name: fresh.load_zip(path) for name, path in zips.items()}
    snapshots = {name: data[0] for name, data in dictionaries.items()}
    pairs = {name: data[1] for name, data in dictionaries.items()}

    excluded = fresh.known_texts(root / "docs/datasets")
    skipped, pool = Counter(), defaultdict(list)
    for source, path in sources.items():
        for src, sid, text, tokens in fresh.sentences(path, source):
            if text in excluded:
                skipped["seen_in_earlier_dataset"] += 1
                continue
            positions = fresh.align(text, tokens)
            if positions is None:
                skipped["unaligned_sentence"] += 1
                continue
            doc = f"ud-{src}:{sid}"
            for i, token in enumerate(tokens):
                form, lemma, upos = token[1], token[2], token[3]
                start, end = positions[i]
                if len(form) < 2 or not all(is_kana(ch) for ch in form) or devoice(form) is None:
                    continue
                if i == 0 or positions[i - 1][1] != start:
                    continue
                if not is_gate_before(text[start - 1]):
                    skipped["hiragana_or_other_before"] += 1
                    continue
                reading = fresh.reading(token)
                category = "positive" if reading == devoice(form) else "control"
                lemmas = [lemma]
                if category == "positive":
                    # The headword written the way the token is written, unvoiced: ダケ → タケ.
                    as_written = devoice(form)
                    unvoiced_surface = (
                        "".join(chr(ord(c) + 96) if "ぁ" <= c <= "ゖ" else c for c in as_written)
                        if "ァ" <= form[0] <= "ヶ" else as_written
                    )
                    lemmas.append(unvoiced_surface)
                spans = [[len(text[:start].encode()), len(text[:end].encode())]]
                if category == "control" and upos in ("VERB", "ADJ"):
                    spans = [[len(text[:start].encode()), len(text[:e].encode())]
                             for e in fresh.aux_chain(tokens, positions, i)]
                key = hashlib.sha256(f"horizon3-rendaku-{version}:{category}:{doc}:{token[0]}".encode()).hexdigest()
                pool[category].append({
                    "key": key, "doc": doc, "text": text, "start": start, "lemma": lemma, "lemmas": lemmas,
                    "reading": reading, "spans": spans, "upos": upos.lower(), "form": form,
                    "ref": f"UD_Japanese-{src.upper()}:{sid}:t{token[0]}",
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
    for dictionary, snapshot in snapshots.items():
        for category, items in selected.items():
            cases = []
            for number, item in enumerate(items, 1):
                entries, accepted = [], []
                for lemma in item["lemmas"]:
                    rows = pairs[dictionary].get((lemma, item["reading"]), [])
                    if rows:
                        accepted.append(lemma)
                    entries += rows
                cases.append({
                    "id": f"h3d{version}-{category}-{number:04d}", "document_id": item["doc"], "domain": "prose",
                    "split": "held_out", "source_text": item["text"],
                    "position": len(item["text"][:item["start"]].encode()), "offset_unit": "utf8_bytes",
                    "dictionary_snapshot": snapshot,
                    "phenomena": ["rendaku" if category == "positive" else "voiced_start_control", item["upos"]],
                    "annotation_status": "verified", "reviewer": REVIEWER, "source_ref": item["ref"],
                    "usage_terms": USAGE, "accepted_spans": item["spans"],
                    "accepted_lemmas": accepted or [item["lemma"]], "accepted_readings": [item["reading"]],
                    "accepted_entries": entries, "forbidden_spans": [], "forbidden_lemmas": [],
                })
            path = args.output / f"{category}-{dictionary}.jsonl"
            path.write_text("".join(json.dumps(case, ensure_ascii=False) + "\n" for case in cases))
            written[path.name] = {
                "sha256": fresh.sha(path), "cases": len(cases),
                "with_dictionary_entry": sum(1 for case in cases if case["accepted_entries"]),
            }
    protocol = {
        "status": "frozen before the first evaluation of the rendaku policy on this set; labels are an automatic "
                  "UD/UniDic conversion, not a manual review",
        "selection": f"SHA-256 of 'horizon3-rendaku-{version}:<category>:<document>:<token>', ascending; one case per "
                     "document and per lemma; lookup outputs unused",
        "limits": LIMITS,
        "pool": {category: len(items) for category, items in pool.items()},
        "selected": {category: len(items) for category, items in selected.items()},
        "positive_lemmas": [item["lemma"] for item in selected["positive"]],
        "skipped": dict(skipped),
        "sources": {name: {"path": str(path), "sha256": fresh.sha(path)} for name, path in {**sources, **zips}.items()},
        "files": written,
    }
    (args.output / "protocol.json").write_text(json.dumps(protocol, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({k: protocol[k] for k in ("pool", "selected", "skipped", "files")}, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
