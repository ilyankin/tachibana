#!/usr/bin/env python3
"""Freeze an unlabelled, model-blind review queue from previously unselected ASDC conversations."""

import argparse
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import re
import unicodedata

SEED = "jpdict-horizon3-reader-review-v1"
QUOTA = 60
KATAKANA = re.compile(r"[ァ-ヶ][ァ-ヶー]+")


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def canonical(text):
    return "".join(char for char in unicodedata.normalize("NFKC", text).casefold()
                   if unicodedata.category(char)[0] not in "PZS" and not char.isspace())


class DuplicateIndex:
    def __init__(self, texts=()):
        self.exact = set()
        self.bags = []
        self.index = defaultdict(set)
        for text in texts:
            self.add(text)

    def add(self, text):
        word = canonical(text)
        bag = {word[i:i + 3] for i in range(len(word) - 2)}
        self.exact.add(word)
        index = len(self.bags)
        self.bags.append(bag)
        for gram in bag:
            self.index[gram].add(index)

    def duplicate(self, text):
        word = canonical(text)
        if word in self.exact:
            return True
        bag = {word[i:i + 3] for i in range(len(word) - 2)}
        for index, count in Counter(i for gram in bag for i in self.index.get(gram, ())).items():
            if count / len(bag | self.bags[index]) >= 0.85:
                return True
        return False


def select(records, previous_texts, previous_groups, quota=QUOTA):
    if quota < 2:
        raise ValueError("at least two records are needed for the sampling strata")
    duplicates = DuplicateIndex(previous_texts)
    groups = set(previous_groups)
    ordered = sorted(records, key=lambda row: hashlib.sha256(f"{SEED}:{row['id']}".encode()).digest())
    selected = []
    for stratum, target in [("katakana_cue", quota // 2), ("general", quota - quota // 2)]:
        count = 0
        for record in ordered:
            text = record["source_text"]
            if (record["document_id"] in groups or not 8 <= len(text) <= 160
                    or not re.search(r"[ぁ-ゖァ-ヶ一-龯]", text)
                    or stratum == "katakana_cue" and not KATAKANA.search(text)
                    or duplicates.duplicate(text)):
                continue
            row = dict(record, stratum=stratum, annotation_status="pending", reviewer=None,
                       tap_utf8=None, accepted_spans=None, accepted_lemmas=None, accepted_readings=None,
                       accepted_entries_by_dictionary=None, is_negative=None,
                       katakana_cues_utf8=[
                           [len(text[:m.start()].encode()), len(text[:m.end()].encode())]
                           for m in KATAKANA.finditer(text)
                       ])
            selected.append(row)
            groups.add(record["document_id"])
            duplicates.add(text)
            count += 1
            if count == target:
                break
        if count != target:
            raise ValueError(f"not enough independent conversations for {stratum}: {count}/{target}")
    return selected


def prepare(source_root):
    acquisition = json.loads((source_root / "acquisition.json").read_text())
    prior_queue = [json.loads(line) for line in (source_root / "review-queue.jsonl").read_text().splitlines()]
    files = {source_root / name for name in ["acquisition.json", "review-queue.jsonl", "selection-protocol.json"]}
    prior = json.loads((source_root / "selection-protocol.json").read_text())
    previous_texts = []
    for row in prior_queue:
        previous_texts.extend([row["source_text"], *row.get("context_before", []), *row.get("context_after", [])])
    collection = source_root.parents[2]
    for relative, expected in prior["files"].items():
        if relative.startswith("docs/datasets/") and Path(relative).suffix in {".jsonl", ".conllu"}:
            path = collection / relative
            if sha256(path) != expected:
                raise ValueError(f"prior dataset changed: {relative}")
            files.add(path)
            lines = path.read_text().splitlines()
            if path.suffix == ".conllu":
                previous_texts.extend(line[9:] for line in lines if line.startswith("# text = "))
            else:
                previous_texts.extend(json.loads(line)["source_text"] for line in lines if line.strip())
    source = next(item for item in acquisition["sources"] if item["id"] == "asdc")
    records = []
    for item in source["files"]:
        if not (item["path"].startswith("raw/asdc/data/main/dialog/text/") and item["path"].endswith(".tsv")):
            continue
        path = source_root / item["path"]
        if sha256(path) != item["sha256"]:
            raise ValueError(f"source changed: {path}")
        files.add(path)
        utterances = list(csv.reader(path.read_text().splitlines(), delimiter="\t"))
        clean = [text.replace("│", "").replace("▁", "\n") for _, text in utterances]
        for index, (speaker, _) in enumerate(utterances):
            records.append(dict(id=f"asdc:{path.stem}:{index + 1}", document_id=f"asdc:{path.stem}",
                source_text=clean[index], speaker=speaker, context_before=clean[max(0, index - 2):index],
                context_after=clean[index + 1:index + 3],
                source_url=f"https://github.com/{source['repo']}/blob/{source['revision']}/data/main/dialog/text/{path.name}#L{index + 1}",
                attribution="Megagon Labs; Yuta Hayashibe et al.", license="CC-BY-4.0"))
    groups = {row["document_id"] for row in prior_queue}
    selected = select(records, previous_texts, groups)
    summary = dict(seed=SEED, rows=len(selected), document_groups=len({row["document_id"] for row in selected}),
        strata=dict(Counter(row["stratum"] for row in selected)),
        prior_document_groups=len(groups), prior_texts=len(previous_texts),
        source_revision=source["revision"], source_normalization="ASDC already applied NFKC and typo corrections",
        dataset_status="pending human review; no word-sense or negative gold")
    return selected, summary, files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    source_root = args.sources.resolve()
    rows, summary, files = prepare(source_root)
    queue = "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows).encode()
    license_path = source_root / "raw/asdc/LICENSE.txt"
    acquisition = json.loads((source_root / "acquisition.json").read_text())
    asdc = next(source for source in acquisition["sources"] if source["id"] == "asdc")
    license_record = next(item for item in asdc["files"] if item["path"] == "raw/asdc/LICENSE.txt")
    if sha256(license_path) != license_record["sha256"]:
        parser.error("ASDC license differs from the acquired source")
    files.add(license_path)
    sheet = ["# Manual annotation queue\n\n"
             "The excerpts have no reference answers yet. Annotate a copy of the JSONL. Record the tap as a UTF-8 "
             "byte offset, accepted spans, lemmas, readings, dictionary entries, whether the case is negative, and "
             "the reviewer. Decide from the text first, then map the answers to dictionary entries without consulting "
             "search order. Ambiguous cases may have multiple answers. Katakana is a cue used during selection.\n"]
    for row in rows:
        sheet.append(f"\n## {row['id']}\n\n> " + row["source_text"].replace("\n", "\n> ") + "\n\n"
                     + f"[Source]({row['source_url']}) · {row['stratum']} · CC BY 4.0\n\n"
                     + "Decision pending. The tap, answers, and reviewer are null.\n")
    payloads = {"review-queue.jsonl": queue, "LICENSE.txt": license_path.read_bytes(),
                "review.md": "\n".join(sheet).encode(),
                "selection-summary.json": (json.dumps(summary, ensure_ascii=False, indent=2) + "\n").encode()}
    if args.check:
        protocol = json.loads((args.output / "protocol.json").read_text())
        if protocol["generator_sha256"] != sha256(Path(__file__)):
            parser.error("selection generator changed")
        for path, expected in protocol["input_files_sha256"].items():
            if sha256(Path(path)) != expected:
                parser.error(f"input changed: {path}")
        for name, data in payloads.items():
            if (args.output / name).read_bytes() != data:
                parser.error(f"review material changed: {name}")
    else:
        if args.output.exists():
            parser.error("output exists; the frozen queue must not be overwritten")
        root = Path(__file__).resolve().parent.parent
        ranking_sources = ["src/japanese_lookup.rs", "src/language/normalize.rs", "src/context.rs",
                           "crates/tachibana-sudachi/src/lib.rs"]
        protocol = dict(seed=SEED, generator_sha256=sha256(Path(__file__)),
            input_files_sha256={str(path): sha256(path) for path in sorted(files)},
            ranking_before_selection={name: sha256(root / name) for name in ranking_sources},
            queue_sha256=hashlib.sha256(queue).hexdigest(),
            policy="One utterance per previously unselected ASDC conversation; half katakana cues, half general. NFKC exact and trigram Jaccard >=0.85 dedup. No SDK, analyzer or dictionary coverage input.",
            annotation="Review a copy; keep this queue unchanged. Cues are not labels. Choose tap and acceptable answers before looking at engine predictions.")
        args.output.mkdir(parents=True)
        payloads["protocol.json"] = (json.dumps(protocol, ensure_ascii=False, indent=2) + "\n").encode()
        for name, data in payloads.items():
            (args.output / name).write_bytes(data)
    print(f"{'Verified' if args.check else 'Prepared'} {len(rows)} pending rows from distinct conversations")


if __name__ == "__main__":
    main()
