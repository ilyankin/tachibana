#!/usr/bin/env python3
"""Model labels for the 12 hand-authored WSD contrast contexts in docs/evaluation/horizon-3/wsd-review.jsonl.

Chosen from the sentence meaning alone, before any lookup or dictionary query. NOT human review: `reviewer` names
the model and the status stays `pending`, so `scripts/wsd-pilot.py` refuses the file until a person verifies it.
Each tap sits on the word; the only accepted span is the word itself.
"""

import argparse
import json
import sys
from pathlib import Path

REVIEWER = "claude-sonnet-5-5: model labels, not human review"
# id: (lemma, reading, why)
LABELS = {
    "wsd-kaku-letter": ("書く", "かく", "write a letter"),
    "wsd-kaku-manners": ("欠く", "かく", "lack manners"),
    "wsd-tatsu-time": ("経つ", "たつ", "time passes"),
    "wsd-tatsu-seat": ("立つ", "たつ", "stand up from a seat"),
    "wsd-au-friend": ("会う", "あう", "meet a friend"),
    "wsd-au-accident": ("遭う", "あう", "meet with an accident"),
    "wsd-au-size": ("合う", "あう", "the size fits"),
    "wsd-literal-write": ("書く", "かく", "kanji spelling fixes the word"),
    "wsd-literal-lack": ("欠く", "かく", "kanji spelling fixes the word"),
    "wsd-literal-elapse": ("経つ", "たつ", "kanji spelling fixes the word"),
    "wsd-literal-stand": ("立つ", "たつ", "kanji spelling fixes the word"),
    "wsd-literal-encounter": ("遭う", "あう", "kanji spelling fixes the word"),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--queue", type=Path, default=Path("docs/evaluation/horizon-3/wsd-review.jsonl"))
    parser.add_argument("--output", type=Path, default=Path("docs/evaluation/horizon-3/wsd-review-model/labels.jsonl"))
    args = parser.parse_args()
    rows = [json.loads(line) for line in args.queue.read_text().splitlines() if line]
    if {row["id"] for row in rows} != set(LABELS) or len(rows) != len(LABELS):
        sys.exit("labels must cover each queue row exactly once")
    if args.output.exists():
        sys.exit("output exists; choose a new path")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x") as out:
        for row in rows:
            lemma, reading, why = LABELS[row["id"]]
            span = row["suggested_span_utf8"]
            raw = row["source_text"].encode()
            if not span[0] <= row["position"] < span[1]:
                sys.exit(f"{row['id']}: suggested span does not contain the tap")
            if raw[span[0]:span[1]].decode() not in (reading, lemma):
                sys.exit(f"{row['id']}: suggested span is not the word {lemma}")
            row.update(
                gold={"accepted_lemmas": [lemma], "accepted_readings": [reading], "accepted_spans": [span]},
                annotation_status="pending", reviewer=REVIEWER, label_source="model", reviewer_note=why)
            out.write(json.dumps(row, ensure_ascii=False) + "\n")
    print(f"wrote {len(rows)} rows to {args.output}")


if __name__ == "__main__":
    main()
