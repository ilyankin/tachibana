#!/usr/bin/env python3
"""Lists every case whose first hit differs between the baseline and a variant (all sets), with the text and the
Top-1 verdict before and after.  changed_cases.py --base REPDIR --var REPDIR --sets sets.tsv > changed.tsv"""
import argparse, json, os, sys
p = argparse.ArgumentParser(); p.add_argument("--base"); p.add_argument("--var"); p.add_argument("--sets"); a = p.parse_args()
print("\t".join(["set", "profile", "id", "split", "domain", "text_with_tap", "base_first", "base_top1", "new_first", "new_top1", "verdict"]))
for line in open(a.sets):
    name, store, ds = line.rstrip("\n").split("\t")
    texts = {}
    for l in open(ds, encoding="utf-8"):
        j = json.loads(l); t = j["source_text"].encode(); pos = j["position"]
        texts[j["id"]] = (t[:pos].decode() + "[" + t[pos:].decode()[:1] + "]" + t[pos:].decode()[1:])
    b = json.load(open(f"{a.base}/{name}.json"))["cases"]; v = json.load(open(f"{a.var}/{name}.json"))["cases"]
    vm = {c["id"]: c for c in v}
    for c in b:
        n = vm[c["id"]]
        for prof in ("reader_extended", "reader_contextual"):
            o, q = c["outcomes"].get(prof), n["outcomes"].get(prof)
            if not o: continue
            f = lambda x: f'{x["top_hit_term"]}/{x["top_hit_reading"]}{x["top_hit_span"]}'
            if f(o) != f(q):
                neg = c["domain"] == "negative"
                ob, nb = (o["false_positive"], q["false_positive"]) if neg else (o["top_1"], q["top_1"])
                verdict = "same" if ob == nb else ("worse" if (ob and not nb) == (not neg) and ob != nb else "better")
                if neg: verdict = "same" if ob == nb else ("worse" if nb else "better")
                else: verdict = "same" if ob == nb else ("better" if nb else "worse")
                print("\t".join([name, prof, c["id"], c["split"], c["domain"], texts[c["id"]], f(o), str(ob), f(q), str(nb), verdict]))
