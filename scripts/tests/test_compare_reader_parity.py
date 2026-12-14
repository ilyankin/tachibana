import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).parents[1] / "compare-reader-parity.py"


def snapshot(tag="verb", limit=16):
    header = dict(schema="reader-parity-v1", dataset="sha", dictionaries=[{"source_sha256": "id"}],
                  options={"limit": limit}, profiles={"extended": {}}, frequency=None, excluded_ids=[], taps=2)
    rows = [header]
    for offset in (0, 3):
        cards = [{"term_tags": ["noun"]}, {"term_tags": [tag if offset else "verb"]}]
        rows.append(dict(profile="extended", case="compound", byte=offset, direct={"hits": []},
                         grouped={"words": []}, reader={"cards": cards}))
    result = b""
    for row in rows:
        body = json.dumps(row, sort_keys=True).encode()
        result += hashlib.sha256(body).hexdigest().encode() + b"\t" + body + b"\n"
    return result


class ParityTest(unittest.TestCase):
    def compare(self, data, code):
        with tempfile.TemporaryDirectory() as tmp:
            before, after = Path(tmp) / "before", Path(tmp) / "after"
            before.write_bytes(snapshot())
            after.write_bytes(data)
            result = subprocess.run([sys.executable, SCRIPT, before, after], capture_output=True, text=True)
            self.assertEqual(result.returncode, code, result.stderr)
            return result.stdout

    def test_equal(self):
        self.assertEqual(self.compare(snapshot(), 0), "")

    def test_lower_card_at_interior_tap(self):
        diff = json.loads(self.compare(snapshot(tag="suffix"), 1))
        self.assertEqual(diff, dict(profile="extended", case="compound", byte=3,
                                    path="reader.cards[1].term_tags[0]", before="verb", after="suffix"))

    def test_invalid_baselines(self):
        rows = snapshot().splitlines(keepends=True)
        for data in (b"", snapshot(limit=1), b"".join(rows[:-1]), snapshot() + rows[-1],
                     snapshot().replace(b"noun", b"verb"), rows[0] + rows[2] + rows[1]):
            with self.subTest(size=len(data)):
                self.assertEqual(self.compare(data, 2), "")
