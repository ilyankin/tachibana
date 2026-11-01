#!/usr/bin/env python3
"""The reader profiles against their baselines (decision 0039), paired by case.

Usage: python3 scripts/promotion-summary.py <run root> ...
Each run root holds {small,core}/<set>-<dictionary>/report.json made with `--baseline`.
"""
import json
import sys
from pathlib import Path

KEYS = [("top_1", "Top-1"), ("top_3", "Top-3"), ("hit_at_5", "Hit@5"), ("candidate_recall", "recall"),
        ("span_exact_match", "span")]
PAIRS = [("reader_extended_baseline", "reader_extended"), ("reader_contextual_baseline", "reader_contextual")]


def main(roots):
    for root in map(Path, roots):
        for report_path in sorted(root.glob("*/*/report.json")):
            edition, name = report_path.parent.parent.name, report_path.parent.name
            report = json.loads(report_path.read_text())
            cases = [c for c in report["cases"] if c["in_dictionary"]]
            negatives = [c for c in report["cases"] if c["outcomes"].get("reader_extended", {}).get("false_positive") is not None
                         and not c["in_dictionary"]]
            for control, profile in PAIRS:
                if profile not in report["variants"] or control not in report["variants"]:
                    continue
                parts = []
                for key, label in KEYS:
                    before = sum(c["outcomes"][control][key] for c in cases)
                    after = sum(c["outcomes"][profile][key] for c in cases)
                    up = sum(1 for c in cases if c["outcomes"][profile][key] and not c["outcomes"][control][key])
                    down = sum(1 for c in cases if c["outcomes"][control][key] and not c["outcomes"][profile][key])
                    if before != after or up or down:
                        parts.append(f"{label} {before}->{after} (+{up}/-{down})")
                fp_before = sum(1 for c in report["cases"] if c["outcomes"][control].get("false_positive"))
                fp_after = sum(1 for c in report["cases"] if c["outcomes"][profile].get("false_positive"))
                if fp_before or fp_after:
                    parts.append(f"FP {fp_before}->{fp_after}")
                print(f"{edition:5} {name:24} n={len(cases):3} {profile.split('_')[1][:3]}: " + (", ".join(parts) or "no change"))


if __name__ == "__main__":
    main(sys.argv[1:])
