#!/usr/bin/env python3
"""Runs the hira-control set through the scan example with the variant given by the environment and counts, per profile,
how many first hits stay the expected katakana word (term and span). Also prints the share kept by Jiten rank bucket.

  JP_KATA_VARIANT=V1 eval_control.py --scan BIN --store STORE --freq ZIP --dic SYSTEM.DIC --set FILE.jsonl --profile extended
Without JP_KATA_VARIANT the baseline is measured. Run with `python3 -I`."""
import argparse, json, os, subprocess, collections, tempfile

p = argparse.ArgumentParser()
for k in ("scan", "store", "freq", "dic", "set", "profile"): p.add_argument("--" + k, required=True)
a = p.parse_args()
cases = [json.loads(l) for l in open(a.set, encoding="utf-8")]
with tempfile.NamedTemporaryFile("w", suffix=".jsonl", delete=False, dir=os.environ.get("TMPDIR")) as f:
    for c in cases:
        f.write(json.dumps({"id": c["id"], "text": c["source_text"], "position": c["position"]}, ensure_ascii=False) + "\n")
out = subprocess.run([a.scan, a.profile, a.store, f.name, a.freq, a.dic], check=True, capture_output=True, text=True).stdout
os.unlink(f.name)
hits = {j["id"]: j["hits"] for j in map(json.loads, out.splitlines())}
buckets = [(0, 5000), (5000, 10000), (10000, 20000), (20000, 40000), (40000, 10**9)]
kept = collections.Counter(); total = collections.Counter(); moved_to = collections.Counter()
for c in cases:
    h = hits[c["id"]]
    ok = bool(h) and h[0]["term"] == c["expected"]["term"] and [h[0]["start"], h[0]["end"]] == c["expected"]["span"]
    b = next(f"{lo}-{hi}" for lo, hi in buckets if lo <= c["jiten_rank"] < hi)
    total[b] += 1; kept[b] += ok
    if not ok and h:
        moved_to[h[0]["term"]] += 1
print(json.dumps({"variant": os.environ.get("JP_KATA_VARIANT", "OFF"), "rank_limit": os.environ.get("JP_KATA_RANK"), "profile": a.profile,
                  "cases": len(cases), "first_hit_is_expected": sum(kept.values()),
                  "by_rank_bucket": {b: f"{kept[b]}/{total[b]}" for b in total}}, ensure_ascii=False))
