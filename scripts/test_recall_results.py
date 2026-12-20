"""Audit the archived release comparison without loading a model or the final cases."""
import json
from pathlib import Path
import unittest

DOCS = Path(__file__).resolve().parents[1] / "docs"
DATA = json.loads((DOCS / "static/recall-0.0.38.json").read_text())
PAGE = (DOCS / "content/docs/recall-results.md").read_text()


def hits(ranks, k):
    return {i for i, rank in enumerate(ranks, 1) if rank and rank <= k}


def counts(ranks):
    return [len(hits(ranks, k)) for k in (1, 5)]


class Comparison(unittest.TestCase):
    # int-cch2sp#ac1
    def test_quality_table_and_paired_losses(self):
        models = DATA["models"]
        base = models[DATA["control"]]["snapshots"]
        self.assertEqual(len(models), 5)
        self.assertEqual(len(DATA["snapshots"]), 4)
        for name, result in models.items():
            self.assertRegex(result["weights"]["revision"], "^[a-f0-9]{40}$")
            self.assertRegex(result["weights"]["sha256"], "^[a-f0-9]{64}$")
            self.assertGreater(result["cost"]["cpu"]["p95"], 0)
            row = f"| {name} |"
            for tag in DATA["snapshots"]:
                snapshot = result["snapshots"][tag]
                ranks = snapshot["ranks"]
                self.assertEqual(len(ranks), 58)
                first, five = counts(ranks)
                row += f" {first}/{five} |"
                changed = set()
                for k in (1, 5):
                    before, after = hits(base[tag]["ranks"], k), hits(ranks, k)
                    paired = snapshot["paired"]["questions"][str(k)]
                    self.assertEqual(sorted(before - after), paired["lost"])
                    self.assertEqual(sorted(after - before), paired["won"])
                    changed.update(before ^ after)
                self.assertEqual(changed, set(map(int, snapshot["changes"])))
            self.assertIn(row, PAGE)

    # int-cch2sp#ac2
    def test_content_and_ranking_stay_separate(self):
        tag = "v0.0.38"
        live = DATA["models"][DATA["control"]]["snapshots"][tag]
        self.assertEqual(counts(live["ranks"]), [31, 45])
        self.assertEqual(live["excluded"], [9, 17, 27, 29, 31, 44])
        for name, first, five in (("subject", 29, 46), ("heading", 30, 45), ("passage", 29, 45)):
            self.assertEqual(counts(DATA["simulations"][tag][name]), [first, five])
        self.assertEqual(counts(DATA["rewrite"]["base"]), [7, 13])
        self.assertEqual(counts(DATA["rewrite"]["treatment"]), [14, 16])


if __name__ == "__main__":
    unittest.main()
