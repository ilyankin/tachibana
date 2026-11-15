#!/usr/bin/env python3
"""Summarizes `jpdict eval --reader-profiles` reports of the baseline and of each variant.

  summarize_eval.py --base REPDIR --variants V1=REPDIR V2=REPDIR ... --out summary.json [--md table.md]

A report directory has one <set>.json per set (the names in sets.tsv). Per profile and per group of sets:
n (in-dictionary positives), Top-1, Top-3, Span exact, false positives / negatives, number of changed first hits
(term, reading or span differs from the baseline; all cases), and named regressions (top_1 true -> false) and
improvements (false -> true). Groups: sdk-eval-v1 split into tuning and held_out; frozen Horizon 3 sets (kolobok and
nyars separately, summed). Run with `python3 -I`.
"""
import argparse, json, os, collections

PROFILES = ("reader_extended", "reader_contextual")


def load(d):
    out = {}
    for f in sorted(os.listdir(d)):
        if f.endswith(".json"):
            out[f[:-5]] = {c["id"]: c for c in json.load(open(os.path.join(d, f)))["cases"]}
    return out


def group_of(name, case):
    if name == "sdk-eval-v1":
        return "sdk-eval-v1/" + case["split"]
    if name == "sdk-eval-v1-nyars":
        return "sdk-eval-v1-nyars/" + case["split"]
    return "frozen-nyars" if name.endswith("nyars") else "frozen-kolobok"


def first(c, prof):
    o = c["outcomes"].get(prof)
    return None if o is None else (o["top_hit_term"], o["top_hit_reading"], tuple(o["top_hit_span"] or ()))


def summarize(base, var):
    res = {}
    for prof in PROFILES:
        agg = collections.defaultdict(lambda: collections.Counter())
        reg = collections.defaultdict(list)
        imp = collections.defaultdict(list)
        for name, cases in var.items():
            for cid, c in cases.items():
                o = c["outcomes"].get(prof)
                if o is None:
                    continue
                b = base[name][cid]
                bo = b["outcomes"][prof]
                for g in (group_of(name, c), "ALL"):
                    a = agg[g]
                    neg = c["domain"] == "negative"
                    ind = c["in_dictionary"] and not neg
                    if ind:
                        a["n"] += 1
                        a["top1"] += o["top_1"]; a["top3"] += o["top_3"]; a["span"] += o["span_exact_match"]
                        a["base_top1"] += bo["top_1"]; a["base_top3"] += bo["top_3"]; a["base_span"] += bo["span_exact_match"]
                    if neg:
                        a["neg"] += 1; a["fp"] += o["false_positive"]; a["base_fp"] += bo["false_positive"]
                    a["cases"] += 1
                    if first(c, prof) != first(b, prof):
                        a["changed_first"] += 1
                if ind and bo["top_1"] != o["top_1"]:
                    (reg if bo["top_1"] else imp)[group_of(name, c)].append(f"{name}:{cid}")
        res[prof] = {"groups": {g: dict(v) for g, v in agg.items()},
                     "regressions_top1": {g: v for g, v in reg.items()}, "improvements_top1": {g: v for g, v in imp.items()}}
    return res


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--base", required=True); p.add_argument("--variants", nargs="+", required=True)
    p.add_argument("--out", required=True); p.add_argument("--md")
    a = p.parse_args()
    base = load(a.base)
    out = {"base": summarize(base, base)}
    for spec in a.variants:
        name, d = spec.split("=", 1)
        out[name] = summarize(base, load(d))
    json.dump(out, open(a.out, "w"), ensure_ascii=False, indent=1)
    if a.md:
        lines = []
        for prof in PROFILES:
            lines.append(f"\n### {prof}\n")
            lines.append("| group | variant | n | Top-1 | Top-3 | Span | FP/neg | changed first hits | Top-1 regressions | Top-1 improvements |")
            lines.append("|---|---|---|---|---|---|---|---|---|---|")
            groups = list(out["base"][prof]["groups"])
            for g in sorted(groups):
                for v in ["base"] + [s.split("=")[0] for s in a.variants]:
                    d = out[v][prof]["groups"].get(g, {})
                    nreg = len(out[v][prof]["regressions_top1"].get(g, [])); nimp = len(out[v][prof]["improvements_top1"].get(g, []))
                    lines.append(f"| {g} | {v} | {d.get('n',0)} | {d.get('top1',0)} | {d.get('top3',0)} | {d.get('span',0)} | "
                                 f"{d.get('fp',0)}/{d.get('neg',0)} | {d.get('changed_first',0)}/{d.get('cases',0)} | {nreg} | {nimp} |")
        open(a.md, "w").write("\n".join(lines) + "\n")
