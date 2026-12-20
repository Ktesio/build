"""Run with python3 scripts/test_recall_eval.py. Never score sealed questions here."""
import json
from pathlib import Path
import tempfile
import unittest

import recall_eval as bench


class FrozenEvaluation(unittest.TestCase):
    def setUp(self):
        self.data = bench.load("recall_eval.json", bench.FROZEN)

    # int-yt811w#ac1
    def test_hash_splits_and_kind_counts(self):
        bench.validate(self.data)
        with self.assertRaises(ValueError):
            bench.load("recall_eval.json", "0" * 64)
        self.data["public"][-1]["family"] = self.data["public"][0]["family"]
        with self.assertRaises(ValueError):
            bench.validate(self.data)

    def test_reject_duplicate_questions(self):
        self.data["fixtures"][-1]["queries"][0] = self.data["public"][0]["queries"][1].upper()
        with self.assertRaises(ValueError):
            bench.validate(self.data)

    # int-yt811w#ac2
    def test_obsolete_cases_and_no_questions_in_records(self):
        rows = [r for r in self.data["fixtures"] if r["split"] == "dev"]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            bench.fixture(root, rows, bench.HOLD["environment"](Path(tmp) / "home", "off"))
            records = {p.stem: p.read_text() for p in (root / ".ktesio").glob("*/*.md")}
            self.assertEqual(len(records), 31)
            for row in rows:
                for q in row["queries"] + [row.get("obsolete", "unused question")]:
                    self.assertFalse(any(q in t for t in records.values()))
                if "prior" in row:
                    old = bench.obsolete_id(row)
                    self.assertIn(row["prior"], records[old])
                    self.assertIn(f'supersedes = ["{old}"]', records[row["id"]])

    def test_ranks_are_bounded(self):
        self.assertIsNone(bench.accepted(["x"] * 10 + ["target"], ["target"]))
        self.assertEqual(bench.summary([{"rank": 2}, {"rank": None}]),
                         dict(n=2, first=0, five=1, mrr10=.25))

    # int-yt811w#ac3
    def test_review_never_changes_primary(self):
        qs = bench.load("bench-recall.json", bench.ORIGINAL)["recall"]
        original = json.dumps(qs)
        rows = [([], ids) for q, ids in qs]
        rows[7][0].extend(["other"] * 4 + ["dec-63pvbj"])
        rows[43][0].append("dec-rn4tt0")
        report = bench.reviewed(rows, self.data["review"])
        self.assertEqual(report["primary"], dict(n=58, first=0, five=0, mrr10=0))
        self.assertEqual(report["useful"]["first"], 0)
        self.assertEqual(report["useful"]["five"], 1)
        self.assertEqual([r["question"] for r in report["gains"]], [8])
        rows[7][0].insert(0, qs[7][1][0])
        self.assertFalse(bench.reviewed(rows, self.data["review"])["gains"])
        self.assertEqual(json.dumps(qs), original)


if __name__ == "__main__":
    unittest.main()
