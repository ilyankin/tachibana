import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("prepare_review", Path(__file__).parents[1] / "prepare-reader-review.py")
review = importlib.util.module_from_spec(spec)
spec.loader.exec_module(review)


class ReviewSelectionTest(unittest.TestCase):
    def test_normalized_and_near_duplicates_are_rejected(self):
        index = review.DuplicateIndex(["予約したホテルの場所を教えてください。", "東京駅の近くにある宿泊施設の予約を明日の朝までに変更してください"])
        self.assertTrue(index.duplicate("予約したﾎﾃﾙの場所を教えてください！"))
        self.assertTrue(index.duplicate("東京駅の近くにある宿泊施設の予約を明日の朝までに変更してくださいね"))
        self.assertFalse(index.duplicate("明日は新幹線で大阪へ行きます"))

    def test_selection_is_deterministic_and_disjoint_by_conversation(self):
        texts = ["東京でホテルを予約します", "大阪駅のレストランを教えてください", "京都でタクシーを呼びました",
                 "名古屋のカフェはどこですか", "横浜で部屋を探しています", "札幌に今朝到着しました", "沖縄は天気が良いです"]
        rows = [dict(id=str(i), document_id=f"conversation:{i}", source_text=text) for i, text in enumerate(texts)]
        rows.append(dict(rows[1], id="same-conversation"))
        previous_groups = {"conversation:0"}
        selected = review.select(rows, [], previous_groups, quota=4)
        self.assertEqual(selected, review.select(list(reversed(rows)), [], previous_groups, quota=4))
        self.assertEqual(len({row["document_id"] for row in selected}), 4)
        self.assertFalse(previous_groups & {row["document_id"] for row in selected})
        for row in selected:
            self.assertIsNone(row["tap_utf8"])
            self.assertIsNone(row["is_negative"])
            self.assertIsNone(row["accepted_entries_by_dictionary"])
            encoded = row["source_text"].encode()
            for start, end in row["katakana_cues_utf8"]:
                self.assertIsNotNone(review.KATAKANA.fullmatch(encoded[start:end].decode()))

    def test_insufficient_data_is_reported_instead_of_relaxing_overlap_rules(self):
        row = dict(id="one", document_id="used", source_text="ホテルを予約しました")
        with self.assertRaises(ValueError):
            review.select([row], [], {"used"}, quota=2)


if __name__ == "__main__":
    unittest.main()
