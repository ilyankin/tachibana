import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("wsd_pilot", Path(__file__).parents[1] / "wsd-pilot.py")
pilot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pilot)


class WsdPilotTests(unittest.TestCase):
    def test_pending_prompts_cannot_become_evaluation_gold(self):
        rows = list(pilot.prompts())
        self.assertEqual(len(rows), 12)
        self.assertEqual(len({row["id"] for row in rows}), 12)
        for row in rows:
            self.assertIsNone(row["gold"])
            with self.assertRaises(ValueError):
                pilot.reviewed(row)

    def test_reviewed_spans_are_validated_in_utf8_bytes(self):
        row = {"id": "test", "source_text": "😀かく", "position": 4,
               "annotation_status": "verified", "reviewer": "test fixture",
               "gold": {"accepted_lemmas": ["書く"], "accepted_readings": ["かく"], "accepted_spans": [[4, 10]]}}
        self.assertEqual(pilot.reviewed(row), row["gold"])
        row["gold"]["accepted_spans"] = [[3, 10]]
        with self.assertRaises(UnicodeDecodeError):
            pilot.reviewed(row)


if __name__ == "__main__":
    unittest.main()
