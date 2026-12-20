"""int-c7c2tr#ac3 — keep omissions, link ties, paging and query families visible."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import recall_trace as trace


class Replay(unittest.TestCase):
    def test_redirected_checkout_fails_before_git(self):
        with tempfile.TemporaryDirectory() as tmp:
            other = Path(tmp) / "other"
            redirection = {"GIT_DIR": str(other / ".git"), "GIT_WORK_TREE": str(other)}
            with patch.dict(os.environ, redirection), patch.object(subprocess, "run") as git:
                with self.assertRaisesRegex(SystemExit, "GIT_DIR"):
                    trace.replay("ktb", ["HEAD"], [], None, None)
                with self.assertRaisesRegex(SystemExit, "GIT_DIR"):
                    trace.BENCH["clone_corpus"](other, "HEAD", Path(tmp) / "copy")
                git.assert_not_called()

    def test_checkout_failure_does_not_log_credentials(self):
        remote = "https://example.invalid/private"
        missing = subprocess.CompletedProcess([], 1)
        origin = subprocess.CompletedProcess([], 0, stdout=remote)
        failed = subprocess.CompletedProcess([], 1, stderr=remote)
        with patch.object(subprocess, "run", side_effect=[missing, origin, origin, failed]):
            with self.assertRaisesRegex(SystemExit, "pinned commit abc") as error:
                trace.BENCH["clone_corpus"]("repo", "abc", "dest")
            self.assertNotIn(remote, str(error.exception))

    def test_family_transitive_across_replacements(self):
        queries = [("one", ["c"]), ("two", ["b", "a"]), ("three", ["b", "c"]), ("four", ["d"])]
        self.assertEqual(trace.families(queries), ["a", "a", "a", "d"])

    def test_fixed_window_exclusion_and_ties(self):
        def row(rank):
            return trace.classify(dict(query="where", expected=["retired", "current"],
                                       candidates=[dict(id="retired", active=False),
                                                   dict(id="current", active=True,
                                                        fixed_rank=rank, tied=rank == 5)],
                                       order=["x"] * ((rank or 12) - 1) + ["current"]))
        before, after = [row(5)], [row(None)]
        self.assertEqual(trace.summary(before)["mrr10"], 0.2)
        self.assertEqual(trace.summary(after), dict(hits=[0, 0, 0], mrr10=0, excluded=1))
        changes = trace.delta(before, after)
        self.assertEqual(changes[5]["lost"], [1])
        self.assertEqual(changes["tie_involved"], [1])
        with self.assertRaises(ValueError):
            trace.classify(dict(query="missing", expected=["absent"], candidates=[]))

    def test_overlapping_second_page_fails(self):
        row = dict(query="where", order=list("abcdefghij"))
        with patch.object(trace, "page", side_effect=lambda *a: row["order"][:a[3]]):
            with self.assertRaisesRegex(ValueError, "second page"):
                trace.check_pages("ktb", ".", row)


if __name__ == "__main__":
    unittest.main()
