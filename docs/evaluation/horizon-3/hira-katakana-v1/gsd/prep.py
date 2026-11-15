import json,re,sys
D="<collection>/docs/datasets/UD_Japanese-GSD/ja_gsd-ud-%s.conllu"
hira=re.compile(r'^[ぁ-ゟ]+$'); kata=re.compile(r'^[゠-ヿー]+$')
sents=[];gold=[]
for split in ("train","dev","test"):
    text=None;sid=None;toks=[]
    def flush():
        global text,sid,toks
        if sid is not None:
            sents.append({"id":f"{split}:{sid}","text":text,"split":split,"toks":toks})
        text=None;sid=None;toks=[]
    for line in open(D%split,encoding="utf8"):
        line=line.rstrip("\n")
        if line.startswith("# sent_id"): sid=line.split("=",1)[1].strip()
        elif line.startswith("# text"): text=line.split("=",1)[1].strip()
        elif not line:
            flush()
        elif not line.startswith("#"):
            c=line.split("\t")
            if "-" in c[0] or "." in c[0]: continue
            toks.append((c[1],c[2],c[3]))
    flush()
# char offsets: tokens concatenate to text (SpaceAfter ignored: check)
out=[];bad=0
for s in sents:
    pos=0;spans=[]
    ok=True
    for f,l,p in s["toks"]:
        i=s["text"].find(f,pos)
        if i<0 or i-pos>2: ok=False;break
        spans.append((i,i+len(f),f,l,p)); pos=i+len(f)
    if not ok: bad+=1; continue
    s["spans"]=spans
    out.append(s)
print("sentences",len(sents),"aligned",len(out),"misaligned",bad)
with open("sents.jsonl","w",encoding="utf8") as f:
    for s in out: f.write(json.dumps({"id":s["id"],"text":s["text"]},ensure_ascii=False)+"\n")
json.dump(out,open("gold-sents.json","w",encoding="utf8"),ensure_ascii=False)
pos=[]
for s in out:
    for a,b,f,l,p in s["spans"]:
        if hira.match(f) and kata.match(l):
            pos.append({"id":s["id"],"text":s["text"],"char_start":a,"char_end":b,"form":f,"lemma":l,"split":s["split"],
                        "position":len(s["text"][:a].encode())})
print("gold positives",len(pos),[(p["form"],p["lemma"],p["split"]) for p in pos])
with open("pos.jsonl","w",encoding="utf8") as f:
    for p in pos: f.write(json.dumps(p,ensure_ascii=False)+"\n")
by={}
for s in out: by.setdefault(s["split"],[]).append(s)
for k,v in by.items(): print(k,len(v),sum(len(x["spans"]) for x in v))
