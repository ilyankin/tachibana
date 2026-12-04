#!/usr/bin/env python3
"""Turn labelled review-v1 rows into `tachibana eval` datasets, one per dictionary (protocol step 3).

Accepted lemma/reading pairs are matched to dictionary rows by exact (term, reading) equality. The lookup code
and ranking order are never consulted. A fragment without a matching row stays in the dataset with no accepted
entries (a coverage limit, not a search error) and is counted in `coverage.json`.
"""

import argparse
import importlib.util
import json
import sys
from itertools import product
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("ud_fresh_eval", HERE / "ud-fresh-eval.py")
fresh = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fresh)

USAGE = "CC BY 4.0; Megagon Labs ASDC; dictionary row identifiers only; model labels, not human review"


def tap_kind(text, tap):
    char = text.encode()[tap:].decode()[0]
    if "ァ" <= char <= "ヶ" or char == "ー":
        return "katakana_tap"
    if "ぁ" <= char <= "ん":
        return "hiragana_tap"
    return "kanji_tap"


def main():
    root = HERE.parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--labels", type=Path, default=Path("docs/evaluation/horizon-3/review-v1-model/labels.jsonl"))
    parser.add_argument("--output", type=Path, default=Path("docs/evaluation/horizon-3/review-v1-model/eval"))
    args = parser.parse_args()
    if args.output.exists():
        sys.exit("output exists; choose a new directory")
    rows = [json.loads(line) for line in args.labels.read_text().splitlines() if line]
    zips = {
        "kolobok": root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip",
        "nyars": root / "nyars_yomitan_20261021.zip",
    }
    args.output.mkdir(parents=True)
    coverage = {}
    for name, path in zips.items():
        snapshot, by_pair, _, _ = fresh.load_zip(path)
        cases, missing = [], []
        for row in rows:
            entries, seen = [], set()
            for lemma, reading in product(row["accepted_lemmas"], row["accepted_readings"]):
                for found in by_pair.get((lemma, reading), []):
                    key = (found["bank"], found["row"])
                    if key not in seen:
                        seen.add(key)
                        entries.append(found)
            if not entries:
                missing.append(row["id"])
            cases.append({
                "id": "h3r-" + row["id"].replace("asdc:", "").replace(":", "-"),
                "document_id": row["document_id"], "domain": "prose", "split": "held_out",
                "source_text": row["source_text"], "position": row["tap_utf8"], "offset_unit": "utf8_bytes",
                "accepted_spans": row["accepted_spans"], "accepted_lemmas": row["accepted_lemmas"],
                "accepted_readings": row["accepted_readings"], "accepted_entries": entries,
                "forbidden_spans": [], "forbidden_lemmas": [], "dictionary_snapshot": snapshot,
                "phenomena": ["review_v1", row["stratum"], tap_kind(row["source_text"], row["tap_utf8"])],
                "annotation_status": row["annotation_status"], "reviewer": row["reviewer"],
                "source_ref": row["source_url"], "usage_terms": USAGE,
            })
        out = args.output / f"review-{name}.jsonl"
        out.write_text("".join(json.dumps(c, ensure_ascii=False) + "\n" for c in cases))
        coverage[name] = {
            "cases": len(cases), "with_dictionary_entry": len(cases) - len(missing),
            "without_entry": missing, "sha256": fresh.sha(out),
        }
    (args.output / "coverage.json").write_text(json.dumps(coverage, ensure_ascii=False, indent=2) + "\n")
    for name, info in coverage.items():
        print(name, info["with_dictionary_entry"], "of", info["cases"], "have an entry; missing:", info["without_entry"])


if __name__ == "__main__":
    main()
