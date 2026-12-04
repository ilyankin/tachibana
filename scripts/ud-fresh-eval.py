#!/usr/bin/env python3
"""Freeze a fresh evaluation set for the Horizon 3 policies from UD Japanese GSD (train) and PUD (test).

Reference labels come from the UD conversion (UniDic lemma, UniDic part of speech, short and long
units); they are independent of Sudachi and of the lookup implementation, but they are automatic,
not a manual review. The script never calls the lookup code. Selection is fixed by SHA-256 order
before any policy is evaluated, one case per sentence and per lemma in every category.

Categories (one JSONL file per category and dictionary):
  names        katakana person names (UniDic 人名) as negatives: a hit over exactly the name span is a
               false positive; names that are themselves dictionary headwords are excluded.
  katakana     katakana common words as positives: guards against losing correct answers.
  boundaries   content words starting with hiragana right after a particle (left-capture risk).
  nested       taps on the inner short-unit components of long-unit compounds.
  inflection   inflected verbs and adjectives with auxiliary chains (cost ordering).
"""

import argparse
import hashlib
import json
import re
import zipfile
from collections import Counter, defaultdict
from pathlib import Path

KATAKANA = re.compile(r"^[ァ-ヶー]{2,}$")
IS_KATAKANA_CHAR = re.compile(r"[ァ-ヶー]")
IS_HIRAGANA_CHAR = re.compile(r"[ぁ-ん]")
LIMITS = {"names": 150, "katakana": 150, "boundaries": 200, "nested": 200, "inflection": 250}
CONTENT = ("NOUN", "VERB", "ADJ", "ADV")
USAGE = "CC BY-SA; UD Japanese GSD/PUD authors; dictionary row identifiers only"
REVIEWER = "ud_unidic_alignment_no_manual_review"


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def hira(text):
    return "".join(chr(ord(c) - 96) if "ァ" <= c <= "ヶ" else c for c in text)


def load_zip(path):
    with zipfile.ZipFile(path) as archive:
        index = json.loads(archive.read("index.json"))
        rows = []
        banks = sorted(
            (n for n in archive.namelist() if re.fullmatch(r"term_bank_[1-9][0-9]*\.json", n)),
            key=lambda n: int(n[10:-5]),
        )
        for bank in banks:
            for number, row in enumerate(json.loads(archive.read(bank)), 1):
                rows.append({"bank": int(bank[10:-5]), "row": number, "term": row[0], "reading": row[1] or ""})
    snapshot = {"title": index["title"], "revision": index["revision"], "source_sha256": sha(path)}
    by_pair, by_term, near = defaultdict(list), defaultdict(list), set()
    for row in rows:
        by_pair[(row["term"], hira(row["reading"] or row["term"]))].append(row)
        by_term[row["term"]].append(row)
        near.add(hira(row["term"]))
        near.add(hira(row["reading"]))
    return snapshot, by_pair, by_term, near


def known_texts(datasets):
    """Every sentence text that appears in any earlier dataset: it is excluded from selection."""
    texts = set()
    for path in datasets.rglob("*.jsonl"):
        if "/raw/" in str(path) or "/archives/" in str(path) or path.parent.name == "fresh-v1":
            continue
        for line in path.read_text(errors="ignore").splitlines():
            try:
                record = json.loads(line)
            except ValueError:
                continue
            if isinstance(record, dict):
                for key in ("source_text", "text", "sentence"):
                    if isinstance(record.get(key), str):
                        texts.add(record[key])
    return texts


def sentences(path, source):
    for block in Path(path).read_text().strip().split("\n\n"):
        lines = block.splitlines()
        text = next((l[9:] for l in lines if l.startswith("# text = ")), None)
        sid = next((l[12:] for l in lines if l.startswith("# sent_id = ")), None)
        tokens = [l.split("\t") for l in lines if l and not l.startswith("#") and l.split("\t")[0].isdigit()]
        if text and sid:
            yield source, sid, text, tokens


def align(text, tokens):
    positions, cursor = [], 0
    for token in tokens:
        found = text.find(token[1], cursor)
        if found < 0 or text[cursor:found].strip():
            return None
        positions.append((found, found + len(token[1])))
        cursor = found + len(token[1])
    return None if text[cursor:].strip() else positions


def misc(token):
    return dict(x.split("=", 1) for x in token[9].split("|") if "=" in x)


def reading(token):
    return hira(misc(token).get("UnidicInfo", "").split(",")[0])


def aux_chain(tokens, positions, i):
    ends = [positions[i][1]]
    for j in range(i + 1, len(tokens)):
        u = tokens[j]
        if positions[j][0] != ends[-1] or not (u[3] == "AUX" or (u[3] == "SCONJ" and u[1] in ("て", "で"))):
            break
        ends.append(positions[j][1])
    return ends


def main():
    repo = Path(__file__).resolve().parents[1]
    root = repo.parent
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=repo / "docs/evaluation/horizon-3/fresh-v1")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("output exists; frozen sets are never overwritten")
    sources = {
        "gsd": root / "docs/datasets/UD_Japanese-GSD/ja_gsd-ud-train.conllu",
        "pud": root / "docs/datasets/context-holdout-sources/raw/pud/ja_pud-ud-test.conllu",
    }
    zips = {
        "kolobok": root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip",
        "nyars": root / "nyars_yomitan_20261021.zip",
    }
    dictionaries = {name: load_zip(path) for name, path in zips.items()}
    snaps = {n: d[0] for n, d in dictionaries.items()}
    pairs = {n: d[1] for n, d in dictionaries.items()}
    terms = {n: d[2] for n, d in dictionaries.items()}
    near = set().union(*(d[3] for d in dictionaries.values()))

    excluded = known_texts(root / "docs/datasets")
    skipped = Counter()
    pool = defaultdict(list)
    for source, path in sources.items():
        for src, sid, text, tokens in sentences(path, source):
            if text in excluded:
                skipped["seen_in_earlier_dataset"] += 1
                continue
            positions = align(text, tokens)
            if positions is None:
                skipped["unaligned_sentence"] += 1
                continue
            doc = f"ud-{src}:{sid}"
            nbytes = lambda n: len(text[:n].encode())  # noqa: E731

            def add(category, i, spans, lemma, reading_, entries, phenomena, extra=None):
                key = hashlib.sha256(f"horizon3-fresh-v1:{category}:{doc}:{tokens[i][0]}".encode()).hexdigest()
                pool[category].append({
                    "key": key, "doc": doc, "text": text, "start": positions[i][0], "lemma": lemma,
                    "reading": reading_, "spans": [[nbytes(a), nbytes(b)] for a, b in spans],
                    "entries": entries, "phenomena": phenomena, "ref": f"UD_Japanese-{src.upper()}:{sid}:t{tokens[i][0]}",
                    "extra": extra or {},
                })

            def exact_both(lemma, reading_):
                if not reading_:
                    return None
                key = (lemma, reading_)
                if not all(pairs[n].get(key) for n in pairs):
                    return None
                return {n: pairs[n][key] for n in pairs}

            for i, t in enumerate(tokens):
                form, lemma, upos, xpos, deprel = t[1], t[2], t[3], t[4], t[7]
                start, end = positions[i]
                rd = reading(t)
                before = text[start - 1] if start else ""
                after = text[end] if end < len(text) else ""
                if KATAKANA.match(form) and "固有名詞-人名" in xpos:
                    adjacent = IS_KATAKANA_CHAR.match(before) or IS_KATAKANA_CHAR.match(after)
                    headword = any(form in terms[n] for n in terms)
                    if not adjacent and not headword and hira(form) in near:
                        add("names", i, [(start, end)], form, rd, None, ["katakana_person_name", "negative"])
                if KATAKANA.match(form) and upos in CONTENT and "固有名詞" not in xpos:
                    entries = exact_both(lemma, rd)
                    if entries:
                        spans = [(start, e) for e in (aux_chain(tokens, positions, i) if upos in ("VERB", "ADJ") else [end])]
                        add("katakana", i, spans, lemma, rd, entries, ["katakana_common", upos.lower()])
                if (i and upos in CONTENT and IS_HIRAGANA_CHAR.match(form[0]) and deprel not in ("fixed", "compound")
                        and positions[i - 1][1] == start and tokens[i - 1][4].startswith("助詞")):
                    entries = exact_both(lemma, rd)
                    if entries:
                        spans = [(start, e) for e in (aux_chain(tokens, positions, i) if upos in ("VERB", "ADJ") else [end])]
                        add("boundaries", i, spans, lemma, rd, entries, ["hiragana_after_particle", upos.lower()])
                if upos in ("NOUN", "VERB", "ADJ") and misc(t).get("LUWBILabel") == "I":
                    entries = exact_both(lemma, rd)
                    if entries:
                        first = i
                        while first > 0 and misc(tokens[first]).get("LUWBILabel") == "I":
                            first -= 1
                        last = i
                        while last + 1 < len(tokens) and misc(tokens[last + 1]).get("LUWBILabel") == "I":
                            last += 1
                        add("nested", i, [(start, end)], lemma, rd, entries, ["long_unit_inner", upos.lower()],
                            {"luw": (positions[first][0], positions[last][1])})
                if upos in ("VERB", "ADJ") and form != lemma and deprel not in ("fixed", "compound"):
                    entries = exact_both(lemma, rd)
                    ends = aux_chain(tokens, positions, i)
                    if entries and ends[-1] - start <= 32 and text[start:ends[-1]] != lemma:
                        add("inflection", i, [(start, e) for e in ends], lemma, rd, entries, ["inflection", upos.lower()])

    selected = {}
    for category, limit in LIMITS.items():
        chosen, docs, keys = [], set(), set()
        for item in sorted(pool[category], key=lambda c: c["key"]):
            unique = item["text"][item["start"]:item["start"] + 1] if category == "names" else item["lemma"]
            ident = item["text"][item["start"]:item["start"] + 8] if category == "names" else unique
            if item["doc"] in docs or ident in keys:
                continue
            docs.add(item["doc"])
            keys.add(ident)
            chosen.append(item)
            if len(chosen) == limit:
                break
        selected[category] = chosen

    args.output.mkdir(parents=True)
    written = {}
    for dictionary, snapshot in snaps.items():
        for category, items in selected.items():
            cases = []
            for number, item in enumerate(items, 1):
                text, start = item["text"], item["start"]
                base = {
                    "id": f"h3f-{category}-{number:04d}", "document_id": item["doc"],
                    "domain": "negative" if category == "names" else "prose", "split": "held_out",
                    "source_text": text, "position": len(text[:start].encode()), "offset_unit": "utf8_bytes",
                    "dictionary_snapshot": snapshot, "phenomena": item["phenomena"], "annotation_status": "verified",
                    "reviewer": REVIEWER, "source_ref": item["ref"], "usage_terms": USAGE,
                }
                if category == "names":
                    base.update(accepted_spans=[], accepted_lemmas=[], accepted_readings=[], accepted_entries=[],
                                forbidden_spans=item["spans"], forbidden_lemmas=[])
                else:
                    entries = list(item["entries"][dictionary])
                    lemmas, readings, spans = [item["lemma"]], [item["reading"]], list(item["spans"])
                    if category == "nested":
                        a, b = item["extra"]["luw"]
                        for span in ((start, b), (a, b)):
                            term = text[span[0]:span[1]]
                            rows = terms[dictionary].get(term, [])
                            if rows and term != item["lemma"]:
                                entries += rows
                                lemmas.append(term)
                                readings += [hira(r["reading"] or r["term"]) for r in rows]
                                spans.append([len(text[:span[0]].encode()), len(text[:span[1]].encode())])
                    base.update(accepted_spans=spans, accepted_lemmas=sorted(set(lemmas)),
                                accepted_readings=sorted(set(readings)), accepted_entries=entries,
                                forbidden_spans=[], forbidden_lemmas=[])
                cases.append(base)
            path = args.output / f"{category}-{dictionary}.jsonl"
            path.write_text("".join(json.dumps(c, ensure_ascii=False) + "\n" for c in cases))
            written[path.name] = {"sha256": sha(path), "cases": len(cases)}

    protocol = {
        "status": "frozen before the first evaluation of the Horizon 3 policies on this set; labels are an "
                  "automatic UD/UniDic conversion, not a manual review",
        "selection": "SHA-256 of 'horizon3-fresh-v1:<category>:<document>:<token>', ascending; one case per "
                     "document and per lemma (names: per surface prefix) in every category; lookup outputs unused",
        "limits": LIMITS,
        "pool": {c: len(v) for c, v in pool.items()},
        "selected": {c: len(v) for c, v in selected.items()},
        "documents": {c: len({i["doc"] for i in v}) for c, v in selected.items()},
        "skipped": dict(skipped),
        "excluded_texts_from_earlier_datasets": len(excluded),
        "sources": {name: {"path": str(p.relative_to(root)), "sha256": sha(p)} for name, p in sources.items()},
        "dictionaries": snaps,
        "script_sha256": sha(Path(__file__)),
        "files": written,
        "name_rule": "UniDic xpos contains 固有名詞-人名, all-katakana, at least two characters, no katakana neighbour, "
                     "not a dictionary headword, and hira(form) is a term or reading of a dictionary (a decoy exists)",
        "name_false_positive": "any hit whose span equals the name span (forbidden_spans, empty forbidden_lemmas)",
    }
    (args.output / "protocol.json").write_text(json.dumps(protocol, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({k: protocol[k] for k in ("pool", "selected", "documents", "skipped",
                                              "excluded_texts_from_earlier_datasets")}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
