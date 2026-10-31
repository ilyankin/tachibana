#!/usr/bin/env python3
"""Extract pinned paradigms without consulting the SDK or its generated answers."""

import argparse
import hashlib
import json
from collections import Counter
from pathlib import Path

REVISION = "e349905eb318471a3ddafd3faf9b3f96c227d425"
SOURCE_SHA256 = "6ba4589cd43846c8afab5bdf5f4c498e03e32849f95c3e5c9840be2975d4b888"
LEXEMES = {
    "食べる": "Ichidan",
    "買う": "Godan",
    "書く": "Godan",
    "泳ぐ": "Godan",
    "話す": "Godan",
    "待つ": "Godan",
    "死ぬ": "Godan",
    "遊ぶ": "Godan",
    "読む": "Godan",
    "帰る": "Godan",
    "行く": "Godan",
    "ある": "Godan",
    "する": "Suru",
    "来る": "Kuru",
}
# Suppletive honorifics and periphrastic constructions need separate lexical targets.
EXCLUDED_TAGS = {"FORM", "ELEV", "HUMB"}
# Bare -な, dictionary-form + な, and -ないで are outside the supported whole-form rules.
EXCLUDED_BUNDLES = {"V;IMP;OBLIG;COL", "V;IMP;OBLIG;NEG", "V;IMP;NEG;COL"}


def scope_exclusion(lemma, form, features):
    tags = set(features.split(";"))
    if lemma == "ある" and {"CAUS", "PASS"}.intersection(tags):
        return "disputed_aru_stem: source has forms such as れる and せる without the lexical stem"
    if lemma == "ある" and form.startswith(("ない", "なかった")):
        return "lexical_suppletion: ない is a separate adjective, outside reverse suffix rules"
    if (lemma == "する" and form.startswith(("さす", "ささ", "さし"))
            or lemma == "来る" and form.startswith(("来さす", "来ささ", "来さし"))):
        return "unsupported_short_causative: irregular verbs are outside this rule group"
    if lemma == "話す" and form.startswith("話さされ"):
        return "unsupported_contraction: short causative passive of a -す verb"
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="jpn from the pinned upstream revision")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    source = args.source.read_bytes()
    if hashlib.sha256(source).hexdigest() != SOURCE_SHA256:
        parser.error("source SHA-256 differs from the pinned J-UniMorph file")
    rows = [line.split("\t") for line in source.decode("utf-8").splitlines() if line]
    if any(len(row) != 3 for row in rows):
        parser.error("expected lemma, form and feature bundle in every row")
    selected = [
        row for row in rows
        if row[0] in LEXEMES
        and not EXCLUDED_TAGS.intersection(row[2].split(";"))
        and row[2] not in EXCLUDED_BUNDLES
    ]
    fixture = "".join("\t".join(row) + "\n" for row in selected).encode("utf-8")
    metadata = {
        "repository": "https://github.com/cl-tohoku/J-UniMorph",
        "revision": REVISION,
        "source": "jpn",
        "source_sha256": SOURCE_SHA256,
        "license": "CC-BY-4.0",
        "fixture_sha256": hashlib.sha256(fixture).hexdigest(),
        "rows": len(selected),
        "feature_bundles": len({row[2] for row in selected}),
        "lexemes": LEXEMES,
        "rows_per_lemma": dict(sorted(Counter(row[0] for row in selected).items())),
        "excluded_tags": sorted(EXCLUDED_TAGS),
        "excluded_bundles": sorted(EXCLUDED_BUNDLES),
        "scope_exclusions": [
            {"lemma": lemma, "form": form, "features": features, "reason": reason}
            for lemma, form, features in selected
            if (reason := scope_exclusion(lemma, form, features))
        ],
    }
    root = Path(__file__).resolve().parent.parent / "third_party" / "j-unimorph"
    outputs = {
        root / "paradigms.tsv": fixture,
        root / "provenance.json": (json.dumps(metadata, ensure_ascii=False, indent=2) + "\n").encode(),
    }
    for path, expected in outputs.items():
        if args.check:
            if not path.is_file() or path.read_bytes() != expected:
                parser.error(f"fixture differs: {path}")
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(expected)
    print(f"{'Checked' if args.check else 'Wrote'} {len(selected)} rows from {REVISION}")


if __name__ == "__main__":
    main()
