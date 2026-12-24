"""Compare what tachibana and hoshidicts answer for the same taps.

Two kinds of requests:
  frozen  the 1330 labelled requests of docs/datasets/context-retrieval-v3 in the collection. tachibana was developed
          against them, so they favour it.
  fresh   one content word per sentence of UD Japanese GSD dev and test, for sentences absent from every frozen set.
          The label is the UD lemma, not a dictionary article.

Run with the collection's 09-experimental/context-ranking/.venv/bin/python after setup.sh:
  quality.py <system.dic>
"""
import json
import random
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TACHIBANA = HERE.parents[1]
COLLECTION = TACHIBANA.parent
WORK = HERE / "work/quality"
RUST = HERE / "work/target-quality/release/examples/hachidori_perf"
CPP = HERE / "work/native/hoshidicts-perf"

sys.path.insert(0, str(COLLECTION / "09-experimental/engine-comparison"))
import prepare  # noqa: E402
import score  # noqa: E402
from score import final  # noqa: E402

ARCHIVES = dict(prepare.ARCHIVES, jiten=COLLECTION / "jiten_freq_global.zip")
DICTIONARIES = ["kolobok", "nyars"]
VARIANTS = {
    "tachibana": ("rust", "-", False),
    "tachibana+jiten": ("rust", "installed", False),
    "tachibana+sudachi": ("rust", "-", True),
    "tachibana+jiten+sudachi": ("rust", "installed", True),
    "hoshidicts": ("cpp", "-", False),
    "hoshidicts+jiten": ("cpp", "installed", False),
}
FRESH_SIZE = 600
CONTENT = {"VERB", "ADJ", "NOUN", "ADV"}
JAPANESE = re.compile("[぀-ヿ一-鿿]")


def sh(*args):
    return subprocess.run([str(a) for a in args], check=True, capture_output=True, text=True).stdout


def lines(path):
    return final.run.read_jsonl(path)


def dump(path, values):
    path.write_text("".join(json.dumps(v, ensure_ascii=False) + "\n" for v in values))


def stores():
    """One store per dictionary, with and without the Jiten ranks, for both engines."""
    out = {}
    for dictionary in DICTIONARIES:
        for frequency in ("-", "installed"):
            store = WORK / f"stores/rust-{dictionary}-{frequency}"
            if not store.exists():
                for archive in [dictionary] + (["jiten"] if frequency == "installed" else []):
                    sh(RUST, "import", store, ARCHIVES[archive])
            out["rust", dictionary, frequency] = store
    titles = {}
    for name in [*DICTIONARIES, "jiten"]:
        target = WORK / f"stores/cpp-{name}"
        marker = target / "title.txt"
        if not marker.exists():
            target.mkdir(parents=True, exist_ok=True)
            marker.write_text(json.loads(sh(CPP, "import", target, ARCHIVES[name]))["title"])
        titles[name] = (target / marker.read_text(), marker.read_text())
    return out, titles


def fresh_tokens():
    """(sentence id, text, byte position, accepted headwords) for one content word of each unseen sentence."""
    seen = set()
    for path in (COLLECTION / "docs/datasets").glob("*/*.jsonl"):
        for line in path.read_text().splitlines():
            try:
                value = json.loads(line)
            except json.JSONDecodeError:
                continue
            if isinstance(value, dict):
                seen.add(value.get("source_text"))
    random_ = random.Random(20261224)
    picked = []
    for split in ("dev", "test"):
        path = COLLECTION / f"docs/datasets/UD_Japanese-GSD/ja_gsd-ud-{split}.conllu"
        for block in path.read_text().split("\n\n"):
            rows = block.splitlines()
            text = next((r.removeprefix("# text = ") for r in rows if r.startswith("# text = ")), None)
            if text is None or text in seen:
                continue
            offset, candidates = 0, []
            tokens = [row.split("\t") for row in rows if not row.startswith("#")]
            # UD marks long-unit words: a token is a whole word when it begins one and the next token begins another.
            begins = ["LUWBILabel=I" not in token[9].split("|") for token in tokens] + [True]
            for index, token in enumerate(tokens):
                _, form, lemma, upos, _, _, _, _, _, misc = token
                start = text.find(form, offset)
                if start < 0:
                    continue
                offset = start + len(form)
                info = next((m for m in misc.split("|") if m.startswith("UnidicInfo=")), "")
                fields = info.removeprefix("UnidicInfo=").split(",")
                base = fields[3] if len(fields) > 3 and fields[3] else lemma
                if upos in CONTENT and JAPANESE.search(base):
                    candidates.append((len(text[:start].encode()), sorted({lemma, base}), begins[index] and begins[index + 1]))
            if candidates:
                position, accepted, whole = random_.choice(candidates)
                sentence = next(r.split("= ", 1)[1] for r in rows if r.startswith("# sent_id"))
                picked.append(dict(id=sentence, source_text=text, position=position, accepted=accepted, whole=whole))
    random_.shuffle(picked)
    return picked[:FRESH_SIZE]


def answers(variant, name, dictionary, requests, rust_stores, titles, analyzer):
    engine, frequency, contextual = VARIANTS[variant]
    out = WORK / f"out/{variant}.{name}"
    if engine == "rust":
        inputs = WORK / f"in/{name}.jsonl"
        sh(RUST, "hits", rust_stores["rust", dictionary, frequency], frequency, inputs, out,
           *([analyzer] if contextual else []))
        rows = lines(out)
        assert [r["id"] for r in rows] == [r["id"] for r in requests]
        return [r["hits"] for r in rows]
    jiten = titles["jiten"] if frequency == "installed" else ("-", "-")
    sh(CPP, "hits", titles[dictionary][0], *jiten, WORK / f"in/{name}.tsv", out, 32, 16)
    rows = json.loads(out.read_text())
    assert [r["id"] for r in rows] == [r["id"] for r in requests]
    articles = ARTICLES[dictionary]
    positions = {r["id"]: r["position"] for r in requests}
    return [hits[:score.LIMIT] for _, hits, _ in score.hoshidicts_hits(rows, articles, positions)]


def write_inputs(name, requests):
    dump(WORK / f"in/{name}.jsonl", [{k: r[k] for k in ("id", "source_text", "position")} for r in requests])
    tails = []
    for request in requests:
        tail = request["source_text"].encode()[request["position"]:].decode()
        tails.append(f"{request['id']}\t" + tail.split("\n")[0].split("\t")[0] + "\n")
    (WORK / f"in/{name}.tsv").write_text("".join(tails))


ARTICLES = {}


def main(analyzer):
    for sub in ("in", "out", "stores"):
        (WORK / sub).mkdir(parents=True, exist_ok=True)
    score.WORK = WORK
    for dictionary in DICTIONARIES:
        path = WORK / f"{dictionary}.articles.json"
        if not path.exists():
            path.write_text(json.dumps(prepare.article_index(dictionary), ensure_ascii=False))
        ARTICLES[dictionary] = score.Articles(dictionary)
    rust_stores, titles = stores()

    frozen = {}
    for name, config in final.SETS.items():
        requests = lines(score.POOLS / f"{name}.inputs.jsonl")
        cases = final.labels(config)
        write_inputs(name, requests)
        positions = {r["id"]: r["position"] for r in requests}
        frozen[name] = {}
        for variant in VARIANTS:
            found = answers(variant, name, config["dictionary"], requests, rust_stores, titles, analyzer)
            outcomes = [score.outcome(c, config, h) for c, h in zip(cases, found, strict=True)]
            summary = score.summarize(cases, config, outcomes, positions)
            covered = [(c, o) for c, o in zip(cases, outcomes) if final.covered(c, config)]
            summary["by_case"] = {c["id"]: [o["top1"], o["article_top1"]] for c, o in covered}
            frozen[name][variant] = summary
        print("frozen", name, flush=True)

    fresh = {}
    sample = fresh_tokens()
    for dictionary in DICTIONARIES:
        name = f"fresh-{dictionary}"
        write_inputs(name, sample)
        headwords = {key.split("\t")[0] for key in ARTICLES[dictionary].index}
        fresh[dictionary] = {}
        for variant in VARIANTS:
            found = answers(variant, name, dictionary, sample, rust_stores, titles, analyzer)
            cases = {}
            for request, hits in zip(sample, found, strict=True):
                if headwords.isdisjoint(request["accepted"]):
                    continue
                right = [h["entry"]["term"] in request["accepted"] for h in hits]
                cases[request["id"]] = [any(right[:1]), any(right[:5]), not hits, request["whole"]]
            fresh[dictionary][variant] = dict(
                covered=len(cases), top1=sum(c[0] for c in cases.values()), top5=sum(c[1] for c in cases.values()),
                empty=sum(c[2] for c in cases.values()), whole=sum(c[3] for c in cases.values()),
                whole_top1=sum(c[0] and c[3] for c in cases.values()), by_case=cases)
        print("fresh", dictionary, flush=True)

    mapping = {d: dict(unmatched=a.unmatched, ambiguous=a.ambiguous) for d, a in ARTICLES.items()}
    report = dict(mapping=mapping, frozen=frozen, fresh_sample=len(sample), fresh=fresh)
    (WORK / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n")

    def pair(rows, index, a, b):
        wins = sum(rows[a][k][index] and not rows[b][k][index] for k in rows[a])
        losses = sum(rows[b][k][index] and not rows[a][k][index] for k in rows[a])
        return wins, losses

    print("mapping", mapping)
    for dictionary in DICTIONARIES:
        sets = [n for n, c in final.SETS.items() if c["dictionary"] == dictionary]
        print("FROZEN", dictionary)
        for variant in VARIANTS:
            total = {k: sum(frozen[n][variant][k] for n in sets) for k in (
                "top1", "article_top1", "top3", "hit5", "covered", "false_positives",
                "top1_tap_inside_word", "covered_tap_inside_word")}
            print(" ", variant, total)
        print("FRESH", dictionary, "of", len(sample))
        for variant, s in fresh[dictionary].items():
            print(" ", variant, {k: v for k, v in s.items() if k != "by_case"})
        for a, b in (("tachibana", "hoshidicts"), ("tachibana+jiten", "hoshidicts+jiten"),
                     ("tachibana+jiten+sudachi", "hoshidicts+jiten")):
            joined = {v: {f"{n}/{k}": c for n in sets for k, c in frozen[n][v]["by_case"].items()} for v in (a, b)}
            print(f"  {a} vs {b}: frozen span+article {pair(joined, 0, a, b)} article {pair(joined, 1, a, b)}"
                  f" fresh top1 {pair({v: fresh[dictionary][v]['by_case'] for v in (a, b)}, 0, a, b)}")
            whole = {v: {k: c for k, c in fresh[dictionary][v]["by_case"].items() if c[3]} for v in (a, b)}
            print(f"    fresh whole words only {pair(whole, 0, a, b)}")


if __name__ == "__main__":
    main(sys.argv[1])
