import json,os,collections,sys
PAIRS=[("reader_extended_baseline","reader_extended_hira_min"),("reader_contextual_baseline","reader_contextual_hira_min")]
def group(name,case):
    if name in("sdk-eval-v1","sdk-eval-v1-nyars"): return name+"/"+case["split"]
    return "frozen-nyars" if name.endswith("nyars") else "frozen-kolobok"
out={}; imp=collections.defaultdict(list); reg=collections.defaultdict(list)
for f in sorted(os.listdir(".")):
    if not f.endswith(".json") or f=="summary.json": continue
    name=f[:-5]; rep=json.load(open(f))
    for c in rep["cases"]:
        for base,var in PAIRS:
            b=c["outcomes"].get(base); v=c["outcomes"].get(var)
            if b is None or v is None: continue
            neg=c["domain"]=="negative"; ind=c["in_dictionary"] and not neg
            for g in (group(name,c),"ALL"):
                a=out.setdefault((var,g),collections.Counter())
                if ind:
                    a["n"]+=1
                    for k,m in (("top1","top_1"),("top3","top_3"),("span","span_exact_match")):
                        a[k+"_b"]+=b[m]; a[k+"_v"]+=v[m]
                if neg: a["neg"]+=1; a["fp_b"]+=b["false_positive"]; a["fp_v"]+=v["false_positive"]
                key=lambda o:(o["top_hit_term"],o["top_hit_reading"],tuple(o["top_hit_span"] or ()))
                if key(b)!=key(v): a["changed"]+=1
            if ind and b["top_1"]!=v["top_1"]:
                (imp if v["top_1"] else reg)[var].append((name,c["id"],c["document_id"],b["top_hit_term"],v["top_hit_term"]))
print("variant group | n top1 base->var | top3 | span | FP | changed first hits")
for (var,g),a in sorted(out.items()):
    print(f"{var:27} {g:22} n={a['n']:4} top1 {a['top1_b']}->{a['top1_v']} top3 {a['top3_b']}->{a['top3_v']} span {a['span_b']}->{a['span_v']} fp {a['fp_b']}->{a['fp_v']}/{a['neg']} changed {a['changed']}")
for var in imp.keys()|reg.keys():
    print(var,"Top-1 improvements",len(imp[var]),"regressions",len(reg[var]))
    for r in imp[var]: print("  +",r)
    for r in reg[var]: print("  -",r)
