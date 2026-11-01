#!/usr/bin/env python3
"""Summarize the fresh-v1 policy runs: control versus policy, paired by case, per edition and dictionary."""
import json
import sys
from pathlib import Path

RELEVANT = {
    "names": [("reader_contextual", "reader_contextual_name_filtered")],
    "katakana": [("reader_contextual", "reader_contextual_name_filtered")],
    "boundaries": [("reader_extended", "reader_extended_boundaries")],
    "nested": [("reader_contextual", "reader_contextual_nested")],
    "inflection": [("reader_extended", "reader_extended_weighted_tie"),
                   ("reader_contextual", "reader_contextual_weighted_tie")],
}
METRICS = [("top_1_in_dict", "Top-1"), ("hit_at_5_in_dict", "Hit@5"),
           ("candidate_recall_in_dict", "recall"), ("false_positive_rate", "FP")]


def rate(group):
    return f"{group['count']}/{group['total']}"


def main(root):
    root = Path(root)
    for edition in ("small", "core"):
        for category, pairs in RELEVANT.items():
            for dictionary in ("kolobok", "nyars"):
                path = root / edition / f"{category}-{dictionary}" / "report.json"
                report = json.loads(path.read_text())
                for control, policy in pairs:
                    # Reports made after decision 0039 compare against the baseline; older ones against the profile.
                    if f"{control}_baseline" in report["variants"]:
                        control = f"{control}_baseline"
                    a, b = report["variants"][control]["overall"], report["variants"][policy]["overall"]
                    row = [edition, category, dictionary, policy.replace("reader_", "")]
                    for key in ("top_1_in_dict", "top_3_in_dict", "returned_candidate_recall_in_dict", "span_exact_match_in_dict"):
                        row.append(f"{key.split('_')[0] if key.startswith('top') else key[:6]}:{rate(a[key])}->{rate(b[key])}")
                    if a["negative_cases"]:
                        row.append(f"FP:{rate(a['false_positive_rate'])}->{rate(b['false_positive_rate'])}")
                    paired = next((p for p in report["paired_comparisons"]
                                   if p["baseline"] == control and p["candidate"] == policy and p["scope"] == "all"), None)
                    if paired:
                        for key, label in METRICS:
                            m = paired[key]
                            if m["total_cases"] and (m["improved_cases"] or m["regressed_cases"]):
                                row.append(f"{label} +{m['improved_cases']}/-{m['regressed_cases']} "
                                           f"CI[{m['bootstrap_ci_95'][0]:+.3f},{m['bootstrap_ci_95'][1]:+.3f}]")
                    print(" | ".join(row))


if __name__ == "__main__":
    main(sys.argv[1])
