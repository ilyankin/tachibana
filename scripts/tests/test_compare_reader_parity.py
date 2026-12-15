import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).parents[1] / "compare-reader-parity.py"


def snapshot(tag="verb", limit=16, schema="reader-parity-v2", field="words"):
    header = dict(schema=schema, dataset="sha", dictionaries=[{"source_sha256": "id"}],
                  options={"limit": limit}, profiles={"extended": {}}, frequency=None, excluded_ids=[], taps=2)
    rows = [header]
    for offset in (0, 3):
        words = [{"term_tags": ["noun"]}, {"term_tags": [tag if offset else "verb"]}]
        rows.append(dict(profile="extended", case="compound", byte=offset, direct={"hits": []},
                         grouped={"words": []}, reader={field: words}))
    result = b""
    for row in rows:
        body = json.dumps(row, sort_keys=True).encode()
        result += hashlib.sha256(body).hexdigest().encode() + b"\t" + body + b"\n"
    return result


class ParityTest(unittest.TestCase):
    def compare(self, data, code, baseline=None):
        with tempfile.TemporaryDirectory() as tmp:
            before, after = Path(tmp) / "before", Path(tmp) / "after"
            before.write_bytes(snapshot() if baseline is None else baseline)
            after.write_bytes(data)
            return self.compare_files(before, after, code)

    def compare_files(self, before, after, code):
        result = subprocess.run([sys.executable, SCRIPT, before, after], capture_output=True, text=True)
        self.assertEqual(result.returncode, code, result.stderr)
        return result.stdout

    def test_eval_words_output(self):
        root = SCRIPT.resolve().parents[1]
        cli = ["cargo", "run", "--quiet", "--locked", "-p", "tachibana-cli", "--"]
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            archive, store, dataset = work / "smoke.zip", work / "store", work / "cases.jsonl"
            subprocess.run([sys.executable, root / "tests/bindings/fixture.py", archive], check=True)
            subprocess.run([*cli, "import", archive, store], cwd=root, check=True, stdout=subprocess.DEVNULL)
            dataset.write_text(json.dumps({
                "id": "raw", "domain": "prose", "document_id": "page", "split": "held_out",
                "source_text": "生", "position": 0, "offset_unit": "utf8_bytes",
                "accepted_spans": [[0, 3]], "accepted_lemmas": ["生"], "accepted_readings": ["なま"],
                "accepted_entries": [{"bank": 1, "row": 1, "term": "生", "reading": "なま"}],
                "dictionary_snapshot": {"title": "smoke", "revision": "1",
                                        "source_sha256": hashlib.sha256(archive.read_bytes()).hexdigest()},
                "phenomena": ["homophone"], "annotation_status": "verified",
                "reviewer": "test", "source_ref": "test", "usage_terms": "CC0",
            }))
            before, after = work / "before.tsv", work / "after.tsv"
            for path in (before, after):
                subprocess.run([*cli, "eval-words", store, dataset, "--parity-output", path],
                               cwd=root, check=True, stdout=subprocess.DEVNULL)
            with before.open("rb") as stream:
                header = json.loads(stream.readline().split(b"\t", 1)[1])
            self.assertEqual(header["schema"], "reader-parity-v2")
            self.assertEqual(self.compare_files(before, after, 0), "")

    def test_equal(self):
        self.assertEqual(self.compare(snapshot(), 0), "")

    def test_lower_word_at_interior_tap(self):
        diff = json.loads(self.compare(snapshot(tag="suffix"), 1))
        self.assertEqual(diff, dict(profile="extended", case="compound", byte=3,
                                    path="reader.words[1].term_tags[0]", before="verb", after="suffix"))

    def test_legacy_snapshots(self):
        legacy = snapshot(schema="reader-parity-v1", field="cards")
        self.assertEqual(self.compare(legacy, 0, legacy), "")
        self.assertEqual(self.compare(legacy, 2), "")

    def test_schema_requires_its_own_reader_field(self):
        for data in (snapshot(field="cards"), snapshot(schema="reader-parity-v1"),
                     snapshot(schema="reader-parity-v3")):
            self.assertEqual(self.compare(data, 2, data), "")

    def test_invalid_baselines(self):
        rows = snapshot().splitlines(keepends=True)
        for data in (b"", snapshot(limit=1), b"".join(rows[:-1]), snapshot() + rows[-1],
                     snapshot().replace(b"noun", b"verb"), rows[0] + rows[2] + rows[1]):
            with self.subTest(size=len(data)):
                self.assertEqual(self.compare(data, 2), "")
