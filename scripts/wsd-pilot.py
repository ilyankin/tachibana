#!/usr/bin/env python3
"""Prepare sense-review prompts or export human-reviewed answers to the SDK evaluator."""

import argparse
import json
import subprocess
from pathlib import Path


PROMPTS = [
    ("kaku-letter", "手紙をかく。", "かく", ["書く", "欠く"]),
    ("kaku-manners", "礼儀をかく。", "かく", ["書く", "欠く"]),
    ("tatsu-time", "時間がたつ。", "たつ", ["経つ", "立つ"]),
    ("tatsu-seat", "席からたつ。", "たつ", ["経つ", "立つ"]),
    ("au-friend", "友達にあう。", "あう", ["合う", "会う", "遭う"]),
    ("au-accident", "事故にあう。", "あう", ["合う", "会う", "遭う"]),
    ("au-size", "サイズがあう。", "あう", ["合う", "会う", "遭う"]),
    ("literal-write", "手紙を書く。", "書く", ["書く", "欠く"]),
    ("literal-lack", "礼儀を欠く。", "欠く", ["書く", "欠く"]),
    ("literal-elapse", "時間が経つ。", "経つ", ["経つ", "立つ"]),
    ("literal-stand", "席から立つ。", "立つ", ["経つ", "立つ"]),
    ("literal-encounter", "事故に遭う。", "遭う", ["合う", "会う", "遭う"]),
]


def prompts():
    for name, text, target, candidates in PROMPTS:
        start = len(text[:text.index(target)].encode("utf-8"))
        yield {"id": f"wsd-{name}", "document_id": f"wsd-{name}",
               "source_text": text, "position": start,
               "suggested_span_utf8": [start, start + len(target.encode("utf-8"))],
               "candidate_spellings": candidates, "annotation_status": "pending",
               "gold": None, "reviewer": None,
               "source_ref": "hand-authored diagnostic contrast; not a corpus holdout"}


def reviewed(row):
    if row.get("annotation_status") != "verified" or not row.get("reviewer") or not isinstance(row.get("gold"), dict):
        raise ValueError(f"{row.get('id')}: human verification and gold are required")
    gold = row["gold"]
    if not gold.get("accepted_lemmas") or not isinstance(gold.get("accepted_readings"), list) or not gold.get("accepted_spans"):
        raise ValueError(f"{row['id']}: gold needs accepted_lemmas, accepted_readings and accepted_spans")
    raw = row["source_text"].encode("utf-8")
    for start, end in gold["accepted_spans"]:
        if not 0 <= start <= row["position"] < end <= len(raw):
            raise ValueError(f"{row['id']}: accepted span must contain the tap")
        raw[:start].decode("utf-8")
        raw[start:end].decode("utf-8")
    return gold


def sdk(binary, *arguments):
    result = subprocess.run([str(binary.resolve()), "--quiet", "--format", "json", *map(str, arguments)],
                            text=True, capture_output=True, check=True)
    return json.loads(result.stdout)["result"]


def export(rows, binary, store):
    # Refuse the whole input before consulting the model or dictionary.
    golds = [reviewed(row) for row in rows]
    dictionaries = sdk(binary, "list", store)
    if len(dictionaries) != 1:
        raise ValueError("pilot export requires a store with exactly one term dictionary")
    dictionary = dictionaries[0]
    snapshot = {key: dictionary[key] for key in ("title", "revision", "source_sha256")}
    results = []
    for row, gold in zip(rows, golds):
        entries = []
        for lemma in gold["accepted_lemmas"]:
            exact = sdk(binary, "lookup", store, lemma)
            for hit in exact[0]["response"]["hits"]:
                if hit["term"] != lemma or (gold["accepted_readings"] and (hit["reading"] or lemma) not in gold["accepted_readings"]):
                    continue
                entry = {"bank": hit["source"]["bank"], "row": hit["source"]["row"], "term": lemma, "reading": hit["reading"]}
                if entry not in entries:
                    entries.append(entry)
        results.append({"id": row["id"], "document_id": row["document_id"], "domain": "wsd_pilot",
                        "split": "held_out", "source_text": row["source_text"], "position": row["position"],
                        "offset_unit": "utf8_bytes", **{key: gold[key] for key in ("accepted_spans", "accepted_lemmas", "accepted_readings")},
                        "accepted_entries": entries, "forbidden_spans": [], "forbidden_lemmas": [],
                        "dictionary_snapshot": snapshot, "phenomena": ["wsd", "hand_authored_diagnostic"],
                        "annotation_status": "verified", "reviewer": row["reviewer"],
                        "source_ref": row["source_ref"], "usage_terms": "CC0-1.0"})
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["prepare", "check", "export"])
    parser.add_argument("--labels", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--store", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/jpdict"))
    args = parser.parse_args()
    if args.action == "prepare":
        rows = list(prompts())
    else:
        if args.labels is None:
            parser.error("--labels is required")
        rows = [json.loads(line) for line in args.labels.read_text().splitlines() if line.strip()]
        if not rows or len({row["id"] for row in rows}) != len(rows):
            parser.error("labels must have unique, nonempty case IDs")
        try:
            for row in rows:
                reviewed(row)
            if args.action == "export":
                if args.store is None:
                    parser.error("--store is required")
                rows = export(rows, args.binary, args.store)
        except (ValueError, UnicodeDecodeError) as error:
            parser.error(str(error))
        if args.action == "check":
            print(f"{len(rows)} reviewed cases")
            return
    if args.output is None:
        parser.error("--output is required")
    with args.output.open("x") as output:
        for row in rows:
            output.write(json.dumps(row, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
