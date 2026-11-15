import json,re,collections,sys
hira=re.compile(r'^[ぁ-ゟ]+$'); kata=re.compile(r'^[゠-ヿー]+$')
sents={s["id"]:s for s in json.load(open("gold-sents.json",encoding="utf8"))}
def gold_for(sid, cstart):
    for a,b,f,l,p in sents[sid]["spans"]:
        if a==cstart: return (a,b,f,l)
    return None
def cpos(text,b): return len(text.encode()[:b].decode())
names=["base","V1","V2","V3-20000","V3-40000","V4-20000","V5","V6-20000"]
res={}
for prof in ("extended","contextual"):
    for n in names:
        c=collections.Counter(); ex=collections.defaultdict(list)
        for line in open(f"out-{prof}-{n}.jsonl",encoding="utf8"):
            j=json.loads(line)
            c["taps"]+=1
            h=j["hits"]
            if not h or "HiraganaToKatakana" not in h[0]["norm"]: continue
            split=j["id"].split(":")[0]
            t=j["text"]; a=cpos(t,h[0]["start"]); b=cpos(t,h[0]["end"])
            g=gold_for(j["id"],a)
            if g is None: lab="unaligned"
            elif hira.match(g[2]) and kata.match(g[3]) and g[1]==b: lab="correct"
            else: lab="wrong"
            c["h2k_first"]+=1; c[lab]+=1; c[(split,lab)]+=1
            if n=="base" and len(ex[lab])<8: ex[lab].append((j["id"],t[a:b],h[0]["term"],t[a:a+8]))
        res[prof,n]=c
        if n=="base":
            for lab in ("wrong","unaligned","correct"): print(prof,"base examples",lab,ex[lab])
print()
print("profile variant taps h2k_first correct wrong unaligned | train dev test: wrong")
for (prof,n),c in res.items():
    print(f"{prof:10} {n:9} {c['taps']:6} {c['h2k_first']:5} ok={c['correct']:2} wrong={c['wrong']:4} unal={c['unaligned']:4} | "
          f"{c[('train','wrong')]:4} {c[('dev','wrong')]:3} {c[('test','wrong')]:3}  correct by split: {c[('train','correct')]} {c[('dev','correct')]} {c[('test','correct')]}")
