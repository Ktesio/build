"""int-c7c2tr#ac2 — paired regression checks apply only to retrieval PRs."""
import sys
import unittest
from unittest.mock import patch

import recall_pair as pair


def rows(*ranks):
    return [(f"question {i}", [f"id-{i}"], rank, [], 0) for i, rank in enumerate(ranks)]


class Pairs(unittest.TestCase):
    def test_equal_totals_report_both_changes(self):
        report = pair.compare(rows(1, None), rows(6, 1))
        self.assertEqual(report[5], dict(base=1, candidate=1, gained=[2], lost=[1]))
        self.assertFalse(pair.regression(report))
        self.assertFalse(pair.regression(pair.compare(rows(3), rows(4))))

    def test_different_targets_and_missing_questions_fail_closed(self):
        for before, after in (([], []), (rows(1), []), (rows(1), [("question 0", [], 1)])):
            with self.assertRaises(ValueError):
                pair.compare(before, after)

    def test_sources(self):
        for area in ("index", "context", "store", "embed"):
            self.assertTrue(pair.retrieval([f"crates/ktesio-{area}/src/lib.rs"]))
        self.assertTrue(pair.retrieval(["ktesio.toml"]))
        self.assertFalse(pair.retrieval(["docs/content/docs/search.md", ".ktesio/decisions/x.md",
                                         "crates/ktesio-context/tests/retrieval.rs"]))

    def test_gate(self):
        for path, old, new, code in [
            ("docs/page.md", 1, None, 0), ("crates/ktesio-context/src/lib.rs", 1, 2, 1),
            ("crates/ktesio-embed/src/lib.rs", 5, 6, 1), ("ktesio.toml", 6, 1, 0),
        ]:
            with self.subTest(path=path), patch.object(sys, "argv", ["pair", "ktb", "--base", "a"]), \
                    patch.object(pair.subprocess, "check_output", return_value=path), \
                    patch.object(pair, "build_base") as build, patch("builtins.print"), \
                    patch.object(pair, "measure", side_effect=[rows(old), rows(new)]):
                self.assertEqual(pair.main(), code)
                self.assertEqual(build.called, pair.retrieval([path]))


if __name__ == "__main__":
    unittest.main()
