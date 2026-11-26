import contextlib
import io
import os
import tempfile
import unittest

from wordfreq.cli import main


class Cli(unittest.TestCase):
    def test_usage(self):
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(main([]), 2)

    def test_top(self):
        with tempfile.NamedTemporaryFile("w", delete=False) as f:
            f.write("a b b")
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(main([f.name, "--top", "1"]), 0)
        os.unlink(f.name)
        self.assertEqual(out.getvalue(), "b\t2\n")
