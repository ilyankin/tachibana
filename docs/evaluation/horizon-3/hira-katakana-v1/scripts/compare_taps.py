#!/usr/bin/env python3
"""Compares tap scans (kata_scan output, tokens mode) of the baseline and of a variant.

  compare_taps.py --base taps-base.jsonl --var taps-var.jsonl [--changed-out changed.jsonl]

Prints one JSON line: taps, taps with a changed first hit, taps where the list as a set changed (must be 0: ranking
only reorders), and the preliminary token compatibility (the first hit's term is the Sudachi token's lemma, surface,
normalized form or katakana surface, and starts at the token start). The compatibility is a PRELIMINARY mark, not gold.
"""
import argparse, json, collections


def to_kata(s):
    return "".join(chr(ord(c) + 0x60) if "ぁ" <= c <= "ゖ" else c for c in s)


def compatible(row):
    t = row["token"]
    names = {t["lemma"], t["normalized"], t["surface"], to_kata(t["surface"])}
    h = row["hits"][0] if row["hits"] else None
    return bool(h and h["term"] in names and h["start"] == t["start"])


def key(h):
    return (h["term"], h["reading"], h["start"], h["end"], tuple(h["entry"]))


if __name__ == "__main__":
    p = argparse.ArgumentParser(); p.add_argument("--base"); p.add_argument("--var"); p.add_argument("--changed-out")
    a = p.parse_args()
    out = collections.Counter(); changed = []
    for lb, lv in zip(open(a.base, encoding="utf-8"), open(a.var, encoding="utf-8")):
        b, v = json.loads(lb), json.loads(lv)
        assert (b["id"], b["position"]) == (v["id"], v["position"])
        out["taps"] += 1
        if sorted(map(key, b["hits"])) != sorted(map(key, v["hits"])):
            out["set_changed"] += 1
        if b["hits"][:1] and [key(h) for h in b["hits"][:1]] != [key(h) for h in v["hits"][:1]]:
            out["first_changed"] += 1
            cb, cv = compatible(b), compatible(v)
            out["compat_lost" if cb and not cv else "compat_gained" if cv and not cb else "compat_same"] += 1
            changed.append({"id": b["id"], "text": b["text"], "position": b["position"], "token": b["token"]["surface"],
                            "base_first": [b["hits"][0]["term"], b["hits"][0]["start"], b["hits"][0]["end"]],
                            "var_first": [v["hits"][0]["term"], v["hits"][0]["start"], v["hits"][0]["end"]],
                            "base_compatible": cb, "var_compatible": cv})
        if b["hits"] != v["hits"]:
            out["order_changed"] += 1
        out["base_compatible_total"] += compatible(b); out["var_compatible_total"] += compatible(v)
    print(json.dumps(out))
    if a.changed_out:
        with open(a.changed_out, "w", encoding="utf-8") as f:
            for c in changed:
                f.write(json.dumps(c, ensure_ascii=False) + "\n")
