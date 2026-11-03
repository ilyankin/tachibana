#!/usr/bin/env python3
"""Freeze a set of taps on a particle right after an auxiliary from UD Japanese GSD (dev and test).

With an analyzer the pool holds hits that start left of the tap. After an auxiliary (た, だ, ない) the left neighbour
and the particle can read like a kanji headword (たか for 多寡, 鷹, 高), and such a hit comes first in the lexical order
because a hit that starts earlier wins a tie of length. The particle under the tap is the answer here, so a hit that
starts on the auxiliary and is not the headword as written is wrong by construction.

A case is a single-character particle token (UPOS ADP, PART, SCONJ or CCONJ) whose left neighbour is an AUX token
adjacent in the text, in a sentence that no earlier dataset used. The accepted answer is the particle token with its
dictionary entries, or a longer expression that starts at the particle; the script labels only the first, so an
expression like かもしれない counts as a miss for every variant alike, and only the changes between variants are
read. The labels are an automatic UD conversion, not a manual review. The script never calls the lookup code.
"""

import argparse
import hashlib
import importlib.util
import json
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("ud_fresh_eval", HERE / "ud-fresh-eval.py")
fresh = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(fresh)

LIMIT = 200
PER_PARTICLE = 40
PARTICLE_TAGS = ("ADP", "PART", "SCONJ", "CCONJ")
USAGE = "CC BY-SA; UD Japanese GSD authors; dictionary row identifiers only"
REVIEWER = "ud_unidic_alignment_no_manual_review"


def main():
    root = HERE.parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=root / "jp-dictionary/docs/evaluation/horizon-3/aux-particle-v1")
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
            for i in range(1, len(tokens)):
                particle, left = tokens[i], tokens[i - 1]
                start, end = positions[i]
                if particle[3] not in PARTICLE_TAGS or left[3] != "AUX" or end - start != 1:
                    continue
                if positions[i - 1][1] != start:
                    continue
                if not any(text[start:end] in terms[name] for name in terms):
                    skipped["particle_not_a_headword"] += 1
                    continue
                key = hashlib.sha256(f"horizon3-aux-particle-v1:{src}:{sid}:{particle[0]}".encode()).hexdigest()
                pool.append({
                    "key": key, "doc": f"ud-{src}:{sid}", "text": text, "start": start, "end": end,
                    "surface": text[start:end], "left": text[positions[i - 1][0]:positions[i - 1][1]],
                    "ref": f"UD_Japanese-GSD:{sid}:t{particle[0]}",
                })
    chosen, docs, per = [], set(), Counter()
    for item in sorted(pool, key=lambda c: c["key"]):
        if item["doc"] in docs or per[item["surface"]] == PER_PARTICLE:
            continue
        docs.add(item["doc"])
        per[item["surface"]] += 1
        chosen.append(item)
        if len(chosen) == LIMIT:
            break

    args.output.mkdir(parents=True)
    written = {}
    for dictionary, snapshot in snapshots.items():
        cases = []
        for number, item in enumerate(chosen, 1):
            text = item["text"]
            byte = lambda index: len(text[:index].encode())
            rows = terms[dictionary].get(item["surface"], [])
            readings = sorted({fresh.hira(row["reading"] or row["term"]) for row in rows})
            cases.append({
                "id": f"h3a-aux-{number:04d}", "document_id": item["doc"], "domain": "prose",
                "split": "held_out", "source_text": text, "position": byte(item["start"]), "offset_unit": "utf8_bytes",
                "dictionary_snapshot": snapshot, "phenomena": ["particle_after_auxiliary"],
                "annotation_status": "verified", "reviewer": REVIEWER, "source_ref": item["ref"], "usage_terms": USAGE,
                "accepted_spans": [[byte(item["start"]), byte(item["end"])]],
                "accepted_lemmas": [item["surface"]], "accepted_readings": readings,
                "accepted_entries": [{"bank": r["bank"], "row": r["row"], "term": r["term"], "reading": r["reading"]} for r in rows],
                "forbidden_spans": [], "forbidden_lemmas": [],
            })
        path = args.output / f"aux-{dictionary}.jsonl"
        path.write_text("".join(json.dumps(case, ensure_ascii=False) + "\n" for case in cases))
        written[path.name] = {
            "sha256": fresh.sha(path), "cases": len(cases),
            "with_dictionary_entry": sum(1 for case in cases if case["accepted_entries"]),
        }
    protocol = {
        "status": "frozen before the demotion of hits that start on an auxiliary was evaluated on this set; labels are "
                  "an automatic UD conversion, not a manual review",
        "selection": "SHA-256 of 'horizon3-aux-particle-v1:<source>:<sentence>:<token>', ascending; one case per "
                     f"document and at most {PER_PARTICLE} per particle",
        "pool": len(pool), "selected": len(chosen), "per_particle": dict(per), "skipped": dict(skipped),
        "files": written,
        "sources": {name: {"path": str(path), "sha256": fresh.sha(path)} for name, path in {**sources, **zips}.items()},
    }
    (args.output / "protocol.json").write_text(json.dumps(protocol, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({k: protocol[k] for k in ("pool", "selected", "per_particle", "skipped", "files")}, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
