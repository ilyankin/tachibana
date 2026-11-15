#!/usr/bin/env python3
"""Step 2: taps over fresh texts and the queue of H2K-first-hit cases (hira-fresh-v1).

  fresh_tatoeba_scan.py sample --tatoeba JPN.TSV.BZ2 --exclude DIR_OR_FILE... --out sample.jsonl [--n 3000]
  fresh_tatoeba_scan.py scan   --scan BIN --store STORE --freq ZIP --dic SYSTEM.DIC --sample sample.jsonl --out taps.jsonl
                               [--profile extended|contextual]    (env JP_KATA_VARIANT etc. passes through)
  fresh_tatoeba_scan.py queue  --taps taps.jsonl --out queue.jsonl

Sampling: all Tatoeba sentences of 6..60 characters whose text is not equal (after NFKC and punctuation removal) to a
source_text of any excluded dataset or of the holdout review queue; ordered by SHA-256("hira-fresh-v1:<id>"), first N.
The queue holds every tap whose first hit comes through HiraganaToKatakana. The label is a PRELIMINARY mark from the
Sudachi token under the tap, never gold; every row has needs_review=true. Run with `python3 -I`.
"""
import argparse, bz2, hashlib, json, os, re, subprocess, sys, unicodedata, glob, collections

PUNCT = re.compile(r"[\s　-〿＀-／：-＠!-/:-@\[-`{-~「」『』、。・…ー]")


def norm(t):
    return PUNCT.sub("", unicodedata.normalize("NFKC", t))


def to_kata(s):
    return "".join(chr(ord(c) + 0x60) if "ぁ" <= c <= "ゖ" else c for c in s)


def sample(a):
    seen = set()
    for path in a.exclude:
        files = glob.glob(os.path.join(path, "**", "*.jsonl"), recursive=True) if os.path.isdir(path) else [path]
        for f in files:
            for line in open(f, encoding="utf-8"):
                try:
                    j = json.loads(line)
                except ValueError:
                    continue
                for k in ("source_text", "text"):
                    if isinstance(j, dict) and isinstance(j.get(k), str):
                        seen.add(norm(j[k]))
    rows = []
    with bz2.open(a.tatoeba, "rt", encoding="utf-8") as f:
        for line in f:
            p = line.rstrip("\n").split("\t")
            if len(p) < 3 or p[1] != "jpn" or not (6 <= len(p[2]) <= 60):
                continue
            if norm(p[2]) in seen:
                continue
            rows.append({"id": f"tatoeba:{p[0]}", "text": p[2], "author": p[3] if len(p) > 3 else ""})
    rows.sort(key=lambda r: hashlib.sha256(("hira-fresh-v1:" + r["id"]).encode()).hexdigest())
    rows = rows[: a.n]
    with open(a.out, "w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(json.dumps({"excluded_texts": len(seen), "sampled": len(rows),
                      "sha256": hashlib.sha256(open(a.out, "rb").read()).hexdigest()}))


def scan(a):
    with open(a.out, "w") as out:
        subprocess.run([a.scan, a.profile, a.store, a.sample, a.freq, a.dic, "tokens"], check=True, stdout=out)


def label(token, top, hits):
    """Preliminary label from the Sudachi token under the tap."""
    names = {token["lemma"], token["normalized"], token["surface"], to_kata(token["surface"])}
    if top["term"] in names and top["start"] == token["start"]:
        return "agrees_with_token"
    if top["end"] > token["end"]:
        within = [h for h in hits if h["start"] == token["start"] and h["end"] == token["end"]
                  and ("HiraganaToKatakana" not in h["norm"]) and h["term"] in names]
        return "top_crosses_token_boundary" + ("_token_word_in_list" if within else "")
    if top["end"] == token["end"] and top["term"] not in names:
        return "same_span_other_headword"
    return "other"


def queue(a):
    total = tapped = 0
    q = []
    for line in open(a.taps, encoding="utf-8"):
        j = json.loads(line)
        total += 1
        hits = j["hits"]
        if not hits or "HiraganaToKatakana" not in hits[0]["norm"]:
            continue
        top = hits[0]
        tb = j["text"].encode()
        written_short = [h for h in hits if "HiraganaToKatakana" not in h["norm"] and h["start"] == top["start"]
                         and h["end"] < top["end"] and len(tb[h["start"]:h["end"]].decode()) >= 2]
        q.append({"id": f'{j["id"]}@{j["position"]}', "source_text": j["text"], "position": j["position"],
                  "offset_unit": "utf8_bytes", "token": j["token"],
                  "first_hit": {k: top[k] for k in ("term", "reading", "start", "end", "norm", "trans", "entry")},
                  "first_hit_surface": tb[top["start"]:top["end"]].decode(),
                  "shorter_hit_as_written": [{"term": h["term"], "reading": h["reading"], "span": [h["start"], h["end"]],
                                              "surface": tb[h["start"]:h["end"]].decode(), "trans": h["trans"]}
                                             for h in written_short[:3]],
                  "has_shorter_as_written": bool(written_short),
                  "preliminary_label": label(j["token"], top, hits),
                  "needs_review": True, "gold": None, "source": "Tatoeba (CC BY 2.0 FR), sentence id in `id`"})
    with open(a.out, "w", encoding="utf-8") as f:
        for r in q:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(json.dumps({"taps": total, "h2k_first": len(q), "with_shorter_written": sum(r["has_shorter_as_written"] for r in q),
                      "labels": collections.Counter(r["preliminary_label"] for r in q)}, ensure_ascii=False))


if __name__ == "__main__":
    p = argparse.ArgumentParser(); sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sample"); s.add_argument("--tatoeba", required=True); s.add_argument("--exclude", nargs="+", default=[])
    s.add_argument("--out", required=True); s.add_argument("--n", type=int, default=3000)
    s = sub.add_parser("scan")
    for k in ("scan", "store", "freq", "dic", "sample", "out"): s.add_argument("--" + k, required=True)
    s.add_argument("--profile", default="extended")
    s = sub.add_parser("queue"); s.add_argument("--taps", required=True); s.add_argument("--out", required=True)
    a = p.parse_args()
    {"sample": sample, "scan": scan, "queue": queue}[a.cmd](a)
