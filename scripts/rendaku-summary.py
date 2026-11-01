#!/usr/bin/env python3
"""Control against rendaku variants, paired by case, for one run root: python3 scripts/rendaku-summary.py <root>."""
import json
import sys
from pathlib import Path

KEYS = ["top_1", "top_3", "hit_at_5", "candidate_recall", "span_exact_match"]
PAIRS = [("reader_extended", "reader_extended_rendaku"), ("reader_contextual", "reader_contextual_rendaku")]


def main(root):
    root = Path(root)
    for edition in ("small", "core"):
        for category in ("positive", "control"):
            for dictionary in ("kolobok", "nyars"):
                report = json.loads((root / edition / f"{category}-{dictionary}" / "report.json").read_text())
                cases = [c for c in report["cases"] if c["in_dictionary"]]
                line = [f"{edition:5} {category:8} {dictionary:8} n={len(cases):3}"]
                for control, policy in PAIRS:
                    # Reports made after decision 0039 compare against the baseline; older ones against the profile.
                    control = f"{control}_baseline" if f"{control}_baseline" in report["variants"] else control
                    parts = []
                    for key in KEYS:
                        before = sum(c["outcomes"][control][key] for c in cases)
                        after = sum(c["outcomes"][policy][key] for c in cases)
                        up = sum(1 for c in cases if c["outcomes"][policy][key] and not c["outcomes"][control][key])
                        down = sum(1 for c in cases if c["outcomes"][control][key] and not c["outcomes"][policy][key])
                        if before != after or up or down:
                            parts.append(f"{key}:{before}->{after}(+{up}/-{down})")
                    line.append(f"{policy.split('_')[1][:3]}: " + (", ".join(parts) or "no change"))
                print(" | ".join(line))


if __name__ == "__main__":
    main(sys.argv[1])
