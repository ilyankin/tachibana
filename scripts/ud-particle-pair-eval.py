#!/usr/bin/env python3
"""Freeze a set of taps on the first particle of a two-character dictionary expression from UD Japanese GSD.

A dictionary expression of two characters that starts on a particle (には, ので, かも) is not put in front of the
particle's own card, because for には a tap on に asks for に. Some pairs are one word, though: UniDic joins ので and
かも into one long unit (`LUWBILabel=B` then `I`). The script derives the pairs that are usually one word from the
training split and writes the evaluation cases from the dev and test splits, which the derivation never read.

A pair is listed when the training split has at least MIN_COUNT adjacent occurrences of it with a dictionary headword
and at least MIN_JOINED of them (as a share) are one long unit. The thresholds are fixed here, before any measurement.

Cases: a long unit is a case whose answer is the whole expression; a pair the analyzer keeps apart is a case whose
answer is the particle. Listed pairs give both kinds. Unlisted pairs that UniDic mostly keeps apart (には, では)
are guards: the answer is the particle, and a policy that takes only the listed pairs must not move them. The labels
are an automatic UD/UniDic conversion, not a manual review. The script never calls the lookup code.
"""

import argparse
import hashlib
import importlib.util
import json
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("ud_fresh_eval", HERE / "ud-fresh-eval.py")
fresh = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(fresh)

MIN_COUNT = 10
MIN_JOINED = 0.5
PER_LISTED_SURFACE = 25
PER_GUARD_SURFACE = 12
GUARD_SURFACES = 8
PARTICLE_TAGS = ("ADP", "PART", "SCONJ", "CCONJ")
USAGE = "CC BY-SA; UD Japanese GSD authors; dictionary row identifiers only"
REVIEWER = "ud_unidic_alignment_no_manual_review"


def pairs(path, source, terms):
    """Yields every adjacent particle-start pair of two characters that some dictionary has as a headword."""
    for src, sid, text, tokens in fresh.sentences(path, source):
        positions = fresh.align(text, tokens)
        if positions is None:
            continue
        for i in range(len(tokens) - 1):
            first, second = tokens[i], tokens[i + 1]
            if positions[i][1] != positions[i + 1][0] or first[3] not in PARTICLE_TAGS:
                continue
            surface = text[positions[i][0]:positions[i + 1][1]]
            if len(surface) != 2 or positions[i][1] - positions[i][0] != 1:
                continue
            if not any(surface in terms[name] for name in terms):
                continue
            yield {
                "src": src, "sid": sid, "text": text, "surface": surface,
                "start": positions[i][0], "middle": positions[i][1], "end": positions[i + 1][1],
                "joined": fresh.misc(second).get("LUWBILabel") == "I",
                "ref": f"UD_Japanese-GSD:{sid}:t{first[0]}",
            }


def main():
    root = HERE.parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=root / "jp-dictionary/docs/evaluation/horizon-3/particle-pair-v1")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("output exists; frozen sets are never overwritten")
    gsd = root / "docs/datasets/UD_Japanese-GSD"
    zips = {
        "kolobok": root / "jp-ru-kolobok-400k-v1.0.1-yomitan.zip",
        "nyars": root / "nyars_yomitan_20261021.zip",
    }
    loaded = {name: fresh.load_zip(path) for name, path in zips.items()}
    snapshots = {name: data[0] for name, data in loaded.items()}
    terms = {name: data[2] for name, data in loaded.items()}

    # The list comes from the training split alone.
    train = Counter()
    for item in pairs(gsd / "ja_gsd-ud-train.conllu", "gsd-train", terms):
        train[(item["surface"], item["joined"])] += 1
    derived = {}
    for surface in sorted({surface for surface, _ in train}):
        joined, apart = train[(surface, True)], train[(surface, False)]
        derived[surface] = {"joined": joined, "apart": apart}
    listed = sorted(
        s for s, c in derived.items()
        if c["joined"] + c["apart"] >= MIN_COUNT and c["joined"] / (c["joined"] + c["apart"]) >= MIN_JOINED
    )
    guards = sorted(
        (s for s, c in derived.items() if s not in listed and c["joined"] + c["apart"] >= MIN_COUNT),
        key=lambda s: -(derived[s]["joined"] + derived[s]["apart"]),
    )[:GUARD_SURFACES]

    excluded = fresh.known_texts(root / "docs/datasets")
    sources = {"gsd-dev": gsd / "ja_gsd-ud-dev.conllu", "gsd-test": gsd / "ja_gsd-ud-test.conllu"}
    pool, skipped = defaultdict(list), Counter()
    for source, path in sources.items():
        for item in pairs(path, source, terms):
            if item["text"] in excluded:
                skipped["seen_in_earlier_dataset"] += 1
                continue
            if item["surface"] not in listed and item["surface"] not in guards:
                continue
            # A pair the analyzer joins is a case for every pair; a guard keeps only the pairs it keeps apart.
            if item["surface"] in guards and item["joined"]:
                skipped["guard_pair_joined_by_unidic"] += 1
                continue
            key = hashlib.sha256(f"horizon3-particle-pair-v1:{item['src']}:{item['sid']}:{item['start']}".encode()).hexdigest()
            pool[item["surface"]].append({**item, "key": key, "doc": f"ud-{item['src']}:{item['sid']}"})

    chosen = []
    for surface in listed + guards:
        cap = PER_LISTED_SURFACE if surface in listed else PER_GUARD_SURFACE
        docs, taken = set(), 0
        for item in sorted(pool[surface], key=lambda c: c["key"]):
            if item["doc"] in docs or taken == cap:
                continue
            docs.add(item["doc"])
            taken += 1
            chosen.append({**item, "kind": "guard" if surface in guards else "listed"})
    chosen.sort(key=lambda c: c["key"])

    args.output.mkdir(parents=True)
    written = {}
    for dictionary, snapshot in snapshots.items():
        cases = []
        for number, item in enumerate(chosen, 1):
            text = item["text"]
            byte = lambda index: len(text[:index].encode())
            whole = [byte(item["start"]), byte(item["end"])]
            particle = [byte(item["start"]), byte(item["middle"])]
            if item["joined"]:
                answer, other, answer_text = whole, particle, item["surface"]
            else:
                answer, other, answer_text = particle, whole, text[item["start"]:item["middle"]]
            rows = terms[dictionary].get(answer_text, [])
            readings = sorted({fresh.hira(row["reading"] or row["term"]) for row in rows})
            cases.append({
                "id": f"h3p-pair-{number:04d}", "document_id": item["doc"], "domain": "prose",
                "split": "held_out", "source_text": text, "position": byte(item["start"]), "offset_unit": "utf8_bytes",
                "dictionary_snapshot": snapshot,
                "phenomena": ["particle_pair", "long_unit" if item["joined"] else "particles_apart", item["kind"]],
                "annotation_status": "verified", "reviewer": REVIEWER, "source_ref": item["ref"], "usage_terms": USAGE,
                "accepted_spans": [answer], "accepted_lemmas": [answer_text], "accepted_readings": readings,
                "accepted_entries": [{"bank": r["bank"], "row": r["row"], "term": r["term"], "reading": r["reading"]} for r in rows],
                "forbidden_spans": [other], "forbidden_lemmas": [],
            })
        path = args.output / f"pair-{dictionary}.jsonl"
        path.write_text("".join(json.dumps(case, ensure_ascii=False) + "\n" for case in cases))
        written[path.name] = {
            "sha256": fresh.sha(path), "cases": len(cases),
            "with_dictionary_entry": sum(1 for case in cases if case["accepted_entries"]),
        }
    protocol = {
        "status": "frozen before the particle-pair policy was evaluated on this set; the list of pairs is derived from "
                  "the UD training split only; labels are an automatic UD/UniDic conversion, not a manual review",
        "derivation": {
            "min_count": MIN_COUNT, "min_joined_share": MIN_JOINED,
            "training_counts": {s: derived[s] for s in listed + guards},
        },
        "listed": listed, "guards": guards,
        "selection": "SHA-256 of 'horizon3-particle-pair-v1:<source>:<sentence>:<char offset>', ascending; at most "
                     f"{PER_LISTED_SURFACE} cases per listed pair and {PER_GUARD_SURFACE} per guard pair, one per document",
        "pool": {s: len(pool[s]) for s in listed + guards}, "selected": len(chosen), "skipped": dict(skipped),
        "files": written,
        "sources": {name: {"path": str(path), "sha256": fresh.sha(path)} for name, path in {**sources, **zips}.items()},
    }
    (args.output / "protocol.json").write_text(json.dumps(protocol, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({k: protocol[k] for k in ("listed", "guards", "pool", "selected", "skipped", "files")}, ensure_ascii=False, indent=1))
    print(json.dumps(protocol["derivation"]["training_counts"], ensure_ascii=False))


if __name__ == "__main__":
    main()
