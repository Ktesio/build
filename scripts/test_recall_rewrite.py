import json
from pathlib import Path
import tempfile
import unittest

import recall_rewrite as rw


class Rewrites(unittest.TestCase):
    # int-xzf7m8#ac1
    def test_only_active_answers_count(self):
        for ids in (["old", "new"], ["old"]):
            with self.assertRaises(ValueError):
                rw.score("new", ids, {"new"})
        with self.assertRaises(ValueError):
            rw.score("old", ["new"], {"new"})
        self.assertIsNone(rw.score("new", [], {"new"}))
        self.assertEqual(rw.score("new", ["other", "new"], {"new", "other"}), 2)

    # int-xzf7m8#ac2
    def test_matched_questions_and_single_sentence_difference(self):
        groups = json.loads((rw.HERE / "recall_rewrite.json").read_text())
        with tempfile.TemporaryDirectory() as tmp:
            before, after = [Path(tmp) / arm for arm in ("before", "after")]
            for root in (before, after):
                rw.HOLD["record"](root, "dec-y33nsy", "SQLite", "Current GC exceptions.")
            questions = rw.populate(before, groups, False)
            self.assertEqual(questions, rw.populate(after, groups, True))
            self.assertEqual(len(set(questions)), 16)
            self.assertEqual(len({target for _, target, _ in questions}), 5)
            for group in groups:
                for item in group["successors"]:
                    path = Path(".ktesio/decisions") / (item["id"] + ".md")
                    text = (after / path).read_text()
                    sentence = item["explanation"] + " "
                    self.assertEqual(text.count(sentence), 1)
                    self.assertEqual(text.replace(sentence, ""), (before / path).read_text())
        self.assertEqual(rw.hits([{"rank": i} for i in [None, 1, 5, 6]]), [1, 2])


if __name__ == "__main__":
    unittest.main()
