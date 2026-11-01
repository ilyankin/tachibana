#!/usr/bin/env python3
"""Freeze a set of taps on the first character of a compound word from UD Japanese GSD (dev and test).

The nested-units policy was first measured on taps inside a compound (`fresh-v1/nested-*`). A tap on the first
character is as common, and there the whole word should come first. A token that opens a UniDic long unit
(`LUWBILabel=B`) followed by inner tokens (`I`) makes the compound; it is a case when the compound text is a headword
of the dictionary. The accepted answer is that headword over the whole compound; the reference is the UD conversion,
an automatic label and not a manual review. The script never calls the lookup code.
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

LIMIT = 150
USAGE = "CC BY-SA; UD Japanese GSD authors; dictionary row identifiers only"
REVIEWER = "ud_unidic_alignment_no_manual_review"


def main():
    root = HERE.parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=root / "jp-dictionary/docs/evaluation/horizon-3/compound-start-v1")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("output exists; frozen sets are never overwritten")
    gsd = root / "docs/datasets/UD_Japanese-GSD"
    sources = {"gsd-dev": gsd / "ja_gsd-ud-dev.conllu", "gsd-test": gsd / "ja_gsd-ud-test.conllu"}
    zips = {
        "kolobok": root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip",
        "nyars": root / "nyars_yomitan_20261021.zip",
    }
    loaded = {name: fresh.load_zip(path) for name, path in zips.items()}
    snapshots = {name: data[0] for name, data in loaded.items()}
    terms = {name: data[2] for name, data in loaded.items()}

    excluded = fresh.known_texts(root / "docs/datasets")
    skipped, pool = Counter(), []
    for source, path in sources.items():
        for src, sid, text, tokens in fresh.sentences(path, source):
            if text in excluded:
                skipped["seen_in_earlier_dataset"] += 1
                continue
            positions = fresh.align(text, tokens)
            if positions is None:
                skipped["unaligned_sentence"] += 1
                continue
            for i, token in enumerate(tokens):
                if fresh.misc(token).get("LUWBILabel") != "B" or token[3] not in ("NOUN", "PROPN"):
                    continue
                last = i
                while last + 1 < len(tokens) and fresh.misc(tokens[last + 1]).get("LUWBILabel") == "I":
                    last += 1
                if last == i:
                    continue
                start, end = positions[i][0], positions[last][1]
                if positions[last][1] - start > 24 or any(
                    positions[j][0] != positions[j - 1][1] for j in range(i + 1, last + 1)
                ):
                    continue
                surface = text[start:end]
                # Only a compound the dictionary knows is a case; the whole word is the answer.
                if not any(surface in terms[name] for name in terms):
                    skipped["compound_not_a_headword"] += 1
                    continue
                key = hashlib.sha256(f"horizon3-compound-start-v1:{src}:{sid}:{tokens[i][0]}".encode()).hexdigest()
                pool.append({
                    "key": key, "doc": f"ud-{src}:{sid}", "text": text, "start": start, "end": end,
                    "surface": surface, "ref": f"UD_Japanese-GSD:{sid}:t{tokens[i][0]}",
                })
    chosen, docs, surfaces = [], set(), set()
    for item in sorted(pool, key=lambda c: c["key"]):
        if item["doc"] in docs or item["surface"] in surfaces:
            continue
        docs.add(item["doc"])
        surfaces.add(item["surface"])
        chosen.append(item)
        if len(chosen) == LIMIT:
            break

    args.output.mkdir(parents=True)
    written = {}
    for dictionary, snapshot in snapshots.items():
        cases = []
        for number, item in enumerate(chosen, 1):
            rows = terms[dictionary].get(item["surface"], [])
            readings = sorted({fresh.hira(row["reading"] or row["term"]) for row in rows})
            cases.append({
                "id": f"h3c-start-{number:04d}", "document_id": item["doc"], "domain": "prose",
                "split": "held_out", "source_text": item["text"],
                "position": len(item["text"][:item["start"]].encode()), "offset_unit": "utf8_bytes",
                "dictionary_snapshot": snapshot, "phenomena": ["compound_start", "long_unit"],
                "annotation_status": "verified", "reviewer": REVIEWER, "source_ref": item["ref"],
                "usage_terms": USAGE,
                "accepted_spans": [[len(item["text"][:item["start"]].encode()), len(item["text"][:item["end"]].encode())]],
                "accepted_lemmas": [item["surface"]], "accepted_readings": readings,
                "accepted_entries": [{"bank": r["bank"], "row": r["row"], "term": r["term"], "reading": r["reading"]} for r in rows],
                "forbidden_spans": [], "forbidden_lemmas": [],
            })
        path = args.output / f"start-{dictionary}.jsonl"
        path.write_text("".join(json.dumps(case, ensure_ascii=False) + "\n" for case in cases))
        written[path.name] = {"sha256": fresh.sha(path), "cases": len(cases),
                              "with_dictionary_entry": sum(1 for case in cases if case["accepted_entries"])}
    protocol = {
        "status": "frozen before the fix to nested units for taps at a compound start was evaluated on this set; "
                  "labels are an automatic UD/UniDic conversion, not a manual review",
        "selection": "SHA-256 of 'horizon3-compound-start-v1:<source>:<sentence>:<token>', ascending; one case per "
                     "document and per compound surface",
        "pool": len(pool), "selected": len(chosen), "skipped": dict(skipped), "files": written,
        "sources": {name: {"path": str(path), "sha256": fresh.sha(path)} for name, path in {**sources, **zips}.items()},
    }
    (args.output / "protocol.json").write_text(json.dumps(protocol, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({k: protocol[k] for k in ("pool", "selected", "skipped", "files")}, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
