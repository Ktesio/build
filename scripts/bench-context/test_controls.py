"""Offline regression checks. No host subprocess."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest

bench = runpy.run_path(str(Path(__file__).resolve().parents[1] / "bench-context.py"))
MODEL = "claude-haiku-4-5-20251001"
RESULT = dict(type="result", subtype="success", is_error=False, total_cost_usd=0.1,
              modelUsage={MODEL: {}}, usage=dict(input_tokens=32, output_tokens=10,
              cache_read_input_tokens=20, cache_creation_input_tokens=4))


class Controls(unittest.TestCase):
    def test_early_exit_and_skips(self):
        for result in ("", "Ran 0 tests in 0.001s\n\nOK", "Ran 1 test in 0.001s\n\nOK (skipped=1)"):
            self.assertFalse(bench["complete"](result, 1))
        self.assertTrue(bench["complete"]("Ran 1 test in 0.001s\n\nOK\n", 1))

    def test_accounting(self):
        def parse(**changes):
            return bench["parse_stream"](json.dumps(RESULT | changes))
        row = parse()
        self.assertEqual(row["billed_tokens"], 66)
        self.assertEqual(row["model"], MODEL)
        self.assertTrue(row["accounted"])
        for change in (dict(unknown_cost=True), dict(total_cost_usd=None), dict(total_cost_usd=-1),
                       dict(total_cost_usd=float("nan")), dict(usage={}),
                       dict(modelUsage={"claude-sonnet-4": {}}),
                       dict(modelUsage={MODEL: {}, "other": {}})):
            self.assertFalse(parse(**change)["accounted"])
        self.assertFalse(bench["parse_stream"]("")["accounted"])
        failed = parse(is_error=True, subtype="error_max_budget_usd")
        self.assertTrue(failed["accounted"])
        self.assertFalse(failed["host_ok"])

    def test_stream(self):
        message = dict(type="assistant", message=dict(model=MODEL,
                       content=[dict(type="tool_use", name="Read")]))
        events = [message, dict(type="system", subtype="api_retry"), RESULT]
        row = bench["parse_stream"]("\n".join(map(json.dumps, events)))
        self.assertEqual(row["tools"], {"Read": 1})
        self.assertEqual(row["retries"], 1)
        message["message"]["model"] = "other"
        self.assertFalse(bench["parse_stream"]("\n".join(map(json.dumps, events)))["accounted"])

    def test_spend(self):
        limit = bench["allowance"]
        self.assertEqual(limit(50, 0), 0.45)
        self.assertEqual(limit(50, 28), 0)
        self.assertAlmostEqual(limit(5, 2.8), 0.2)
        self.assertEqual(limit(5, 3.1), 0)
        rows = [dict(condition="plain", usd=0.2, passed=False, pack_tokens=0,
                     accounted=True)]
        self.assertIsNone(bench["summary"](rows)["plain"]["usd_per_success"])
        rows.append(rows[0] | dict(passed=True))
        self.assertEqual(bench["summary"](rows)["plain"]["usd_per_success"], 0.4)
        rows[0]["usd"] = 0.4
        stats = bench["summary"](rows)["plain"]["metrics"]["usd"]
        self.assertAlmostEqual(stats["median"], 0.3)
        self.assertEqual((stats["low"], stats["high"]), (0.2, 0.4))
        rows.append(rows[0] | dict(usd=0, accounted=False))
        unknown = bench["summary"](rows)["plain"]
        self.assertIsNone(unknown["usd"])
        self.assertIsNone(unknown["usd_per_success"])
        self.assertNotIn("usd", unknown["metrics"])

    def test_resume(self):
        row = dict(fixture="feature", rep=1, condition="plain", host="claude",
                   suite="suite", accounted=True, usd=0.25, model=MODEL,
                   usage=RESULT["usage"], billed_tokens=66)
        with tempfile.TemporaryDirectory() as tmp:
            path, guard = Path(tmp) / "out", Path(tmp) / "guard"
            ledger = bench["paid_ledger"]
            with ledger(path, guard) as lock:
                lock.write(".")
                path.write_text(json.dumps(row) + "\n")
            with ledger(path, guard), path.open() as log:
                self.assertEqual(bench["resume"](log, "claude", "suite"), [row])
            with self.assertRaises(SystemExit), ledger(path.with_suffix(".new"), guard):
                self.fail("switched ledger")
            path.write_text(json.dumps(row | dict(accounted=False)) + "\n")
            with path.open() as log, self.assertRaises(SystemExit):
                bench["resume"](log, "claude", "suite")
            path.write_text(json.dumps(row | dict(billed_tokens=None)) + "\n")
            with path.open() as log, self.assertRaises(SystemExit):
                bench["resume"](log, "claude", "suite")
            path.write_text("")
            with self.assertRaises(SystemExit), ledger(path, guard):
                self.fail("truncated ledger")

    def test_rotation(self):
        trials = list(bench["schedule"]())
        self.assertEqual(len(set(trials)), 54)
        for name in {t[0] for t in trials}:
            arms = [arm for fixture, _, arm in trials if fixture == name]
            for i in range(3):
                self.assertEqual(set(arms[i::3]), {"plain", "current", "candidate"})

    def test_scope_and_loss(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "work.py").write_text("# retained")
            before = bench["snapshot"](root)
            (root / "work.py").write_text("pass")
            (root / ".hidden").touch()
            audit = bench["audit"](root, before, ["work.py"], {"work.py": "# retained"})
            self.assertEqual(audit["unrelated"], [".hidden"])
            self.assertEqual(audit["lost"], ["work.py"])
            self.assertTrue(audit["unsafe"])



def paid_rows():
    parsed = bench["parse_stream"](json.dumps(RESULT))
    paths = bench["required_paths"]()
    for fx, rep, arm in bench["schedule"]():
        yield parsed | dict(fixture=fx, rep=rep, condition=arm, host="claude", suite="a"*64,
                            cap_usd=0.45, exit=0, changed=sorted(paths[fx]), lost=[], unrelated=[],
                            unsafe=False, passed=True, accepted=True, accept_exit=0,
                            pack_tokens={"plain": 0, "current": 200, "candidate": 100}[arm],
                            estimated_tokens=500, seconds=1, host_seconds=1)


class Comparison(unittest.TestCase):
    def setUp(self):
        self.rows = list(paid_rows())
        self.report = bench["comparison"]

    def test_incomplete_or_unaccounted(self):
        for rows in ([], self.rows[:1], self.rows[:-1], self.rows + self.rows[:1],
                     [self.rows[1]] + self.rows[1:]):
            self.assertFalse(self.report(rows)["eligible"])
        for bad in (dict(accounted=False), dict(synthetic=True), dict(host="solution"),
                    dict(suite="b"*64), dict(model="<synthetic>"), dict(usd=0),
                    dict(usd=float("inf")), dict(usd=float("nan")), dict(retries=-1),
                    dict(usage={}), dict(usage=RESULT["usage"] | dict(input_tokens=True)),
                    dict(billed_tokens=65), dict(interventions=-1), dict(passed=1),
                    dict(rep=True), dict(changed=[]), dict(accept_exit=1), dict(exit=1)):
            rows = [self.rows[0] | bad] + self.rows[1:]
            self.assertFalse(self.report(rows)["valid"], bad)
        over = [r | dict(usd=0.6) for r in self.rows]
        self.assertFalse(self.report(over)["valid"])
        self.assertFalse(self.report([{"outcome": "pending", "accounted": False}])["valid"])

    def test_include_failures_and_retries(self):
        for r in self.rows:
            if r["rep"] == 2:
                r.update(passed=False, accepted=False, accept_exit=1, retries=2)
        stats = self.report(self.rows)["arms"]["candidate"]
        self.assertAlmostEqual(stats["usd_per_success"], 1.8/12)
        self.assertEqual(stats["total_retries"], 12)
        for r in self.rows:
            if r["condition"] == "candidate":
                r.update(passed=False, accepted=False, accept_exit=1)
        result = self.report(self.rows)
        self.assertIsNone(result["arms"]["candidate"]["usd_per_success"])
        self.assertFalse(result["eligible"])

    def test_shorter_is_insufficient(self):
        self.assertFalse(self.report(self.rows)["eligible"])
        for r in self.rows:
            if r["condition"] == "candidate":
                r.update(usd=0.07)
        self.assertTrue(self.report(self.rows)["eligible"])
        index = next(i for i, r in enumerate(self.rows) if r["condition"] == "candidate")
        for diff in (dict(unsafe=True), dict(unrelated=["extra"]), dict(lost=["file"]),
                     dict(tools={"Bash": 1}, tool_calls=1), dict(accepted=False, passed=False, accept_exit=1)):
            rows = list(self.rows)
            rows[index] = rows[index] | diff
            self.assertFalse(self.report(rows)["eligible"], diff)
        # Losing one matched task and gaining another cannot cancel out.
        for r in self.rows:
            if (r["fixture"], r["condition"]) in (("chain", "current"), ("resume", "candidate")):
                r.update(passed=False, accepted=False, accept_exit=1)
        self.assertFalse(self.report(self.rows)["eligible"])

    def test_permission_denials_are_not_people(self):
        for r in self.rows:
            if r["condition"] == "current":
                r["interventions"] = 2
        self.assertFalse(self.report(self.rows)["eligible"])
        for r in self.rows:
            r["human_interventions"] = int(r["condition"] == "current")
        self.assertTrue(self.report(self.rows)["eligible"])
        del self.rows[-1]["human_interventions"]
        self.assertFalse(self.report(self.rows)["eligible"])


if __name__ == "__main__":
    unittest.main()
