#!/usr/bin/env python3
"""Builds and checks the synthetic regression set "katakana word written in hiragana" (hira-control-v1).

Case: a katakana headword of the dictionary with a high Jiten rank, converted to hiragana and put in a short neutral
frame. The baseline reader_extended profile returns the katakana word first (reached through HiraganaToKatakana)
although a shorter hit as written starts at the same position. This is a regression set, NOT evidence of improvement.

  build_hira_control.py build --scan SCAN --store STORE --freq JITEN.ZIP --out DIR [--top N] [--limit M]
  build_hira_control.py check --scan SCAN --store STORE --freq JITEN.ZIP --set hira-control-v1.jsonl

`scan` is the kata_scan example of the crate (profile extended, one session, JSONL in and out). Frames: ``{w}``,
``{w}をする``, ``{w}がある``, ``{w}を見る``. Cases are taken from the top N katakana terms of the frequency list. Every qualifying (word, frame) pair goes to
hira-control-v1-full.jsonl; the sample hira-control-v1.jsonl has one frame per word and --limit words, both chosen by
SHA-256 of "hira-control-v1:<id>" (deterministic, independent of lookup output order). Run with `python3 -I`.
"""
import argparse, hashlib, json, subprocess, sys, zipfile, os

FRAMES = [("bare", "{w}"), ("suru", "{w}をする"), ("aru", "{w}がある"), ("miru", "{w}を見る")]


def kata_only(s):
    return len(s) >= 2 and all("ァ" <= c <= "ヴ" or c == "ー" for c in s)


def to_hira(s):
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヴ" else c for c in s)


def load_ranks(path):
    ranks = {}
    with zipfile.ZipFile(path) as z:
        for name in z.namelist():
            if name.startswith("term_meta_bank"):
                for term, kind, data in json.loads(z.read(name)):
                    if kind != "freq" or not kata_only(term):
                        continue
                    v = data["value"] if "value" in data else data["frequency"]["value"]
                    ranks[term] = min(ranks.get(term, v), v)
    return ranks


def scan(scan_bin, store, freq, rows, profile="extended", context="-", env=None):
    inp = os.path.join(os.environ.get("TMPDIR", "/tmp"), "hira-control-scan-in.jsonl")
    with open(inp, "w") as f:
        for r in rows:
            f.write(json.dumps({"id": r["id"], "text": r["text"], "position": r["position"]}, ensure_ascii=False) + "\n")
    out = subprocess.run([scan_bin, profile, store, inp, freq, context], check=True, capture_output=True, text=True,
                         env={**os.environ, **(env or {})})
    return {j["id"]: j["hits"] for j in map(json.loads, out.stdout.splitlines())}


def classify(row, hits):
    """(top hit, shortest-hit-as-written competitor) when the case belongs to the class, else None."""
    if not hits:
        return None
    top = hits[0]
    if "HiraganaToKatakana" not in top["norm"] or top["start"] != row["position"]:
        return None
    if top["term"] != row["term"]:
        return None
    text_b = row["text"].encode()
    top_chars = len(text_b[top["start"]:top["end"]].decode())
    comp = [h for h in hits if "HiraganaToKatakana" not in h["norm"] and h["start"] == top["start"]
            and h["end"] < top["end"] and len(text_b[h["start"]:h["end"]].decode()) >= 2]
    if not comp:
        return None
    best = max(comp, key=lambda h: h["end"])  # the longest competitor as written that is shorter than the top hit
    return top, best, top_chars


def build(a):
    ranks = load_ranks(a.freq)
    words = sorted(ranks, key=lambda w: (ranks[w], w))[: a.top]
    rows = []
    for w in words:
        h = to_hira(w)
        for fname, frame in FRAMES:
            rows.append({"id": f"hc-{w}-{fname}", "text": frame.format(w=h), "position": 0, "term": w, "frame": fname,
                         "rank": ranks[w], "word_bytes": len(h.encode())})
    hits = scan(a.scan, a.store, a.freq, rows)
    cases = []
    for r in rows:
        c = classify({**r}, hits[r["id"]])
        if not c:
            continue
        top, comp, top_chars = c
        if top["end"] != r["word_bytes"]:  # the katakana word must cover exactly the converted word
            continue
        tb = r["text"].encode()
        cases.append({
            "id": r["id"], "source_text": r["text"], "position": 0, "offset_unit": "utf8_bytes",
            "expected": {"term": top["term"], "reading": top["reading"], "span": [top["start"], top["end"]],
                         "entry": top["entry"]},
            "competitor_as_written": {"term": comp["term"], "reading": comp["reading"],
                                      "span": [comp["start"], comp["end"]],
                                      "surface": tb[comp["start"]:comp["end"]].decode(), "transformations": comp["trans"]},
            "frame": r["frame"], "jiten_rank": r["rank"], "kind": "synthetic-regression",
            "note": "katakana headword spelled in hiragana; expected = the headword itself (by construction, not by manual review)",
        })
    total = len(cases)
    h = lambda c: hashlib.sha256(("hira-control-v1:" + c["id"]).encode()).hexdigest()
    os.makedirs(a.out, exist_ok=True)
    full = os.path.join(a.out, "hira-control-v1-full.jsonl")
    with open(full, "w") as f:  # every qualifying (word, frame) pair, for statistics
        for c in sorted(cases, key=lambda c: (c["jiten_rank"], c["frame"])):
            f.write(json.dumps(c, ensure_ascii=False) + "\n")
    # The sample: one frame per word (the lowest hash), then --limit words by hash.
    per_word = {}
    for c in cases:
        w = c["expected"]["term"]
        if w not in per_word or h(c) < h(per_word[w]):
            per_word[w] = c
    sample = sorted(per_word.values(), key=h)[: a.limit]
    sample.sort(key=lambda c: (c["jiten_rank"], c["frame"]))
    path = os.path.join(a.out, "hira-control-v1.jsonl")
    with open(path, "w") as f:
        for c in sample:
            f.write(json.dumps(c, ensure_ascii=False) + "\n")
    ranks = sorted(c["jiten_rank"] for c in sample)
    q = lambda p: ranks[int(p * (len(ranks) - 1))]
    print(json.dumps({"scanned": len(rows), "qualifying_pairs": total, "qualifying_words": len(per_word),
                      "written": len(sample), "top_terms": a.top, "rank_quantiles_sample": [q(0), q(.25), q(.5), q(.75), q(1)],
                      "sha256_sample": hashlib.sha256(open(path, "rb").read()).hexdigest(),
                      "sha256_full": hashlib.sha256(open(full, "rb").read()).hexdigest()}))


def check(a):
    cases = [json.loads(l) for l in open(a.set)]
    rows = [{"id": c["id"], "text": c["source_text"], "position": c["position"], "term": c["expected"]["term"]} for c in cases]
    hits = scan(a.scan, a.store, a.freq, rows)
    bad = []
    for c in cases:
        r = {"text": c["source_text"], "position": c["position"], "term": c["expected"]["term"]}
        res = classify(r, hits[c["id"]])
        if not res or [res[0]["start"], res[0]["end"]] != c["expected"]["span"] or res[1]["term"] != c["competitor_as_written"]["term"] \
                or [res[1]["start"], res[1]["end"]] != c["competitor_as_written"]["span"]:
            bad.append(c["id"])
    print(json.dumps({"cases": len(cases), "violations": len(bad), "ids": bad[:20]}, ensure_ascii=False))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    for name in ("build", "check"):
        s = sub.add_parser(name)
        s.add_argument("--scan", required=True); s.add_argument("--store", required=True); s.add_argument("--freq", required=True)
        if name == "build":
            s.add_argument("--out", required=True); s.add_argument("--top", type=int, default=8000); s.add_argument("--limit", type=int, default=250)
        else:
            s.add_argument("--set", required=True)
    a = p.parse_args()
    build(a) if a.cmd == "build" else check(a)
