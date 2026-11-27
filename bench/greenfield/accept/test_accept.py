import contextlib
import io
import os
import tempfile
import unittest

from wordfreq.cli import main
from wordfreq.core import count


class Accept(unittest.TestCase):
    def test_count(self):
        self.assertEqual(count("Don't stop, don't STOP! 'Quoted' x2 x2"), {"don't": 2, "stop": 2, "quoted": 1, "x2": 2})
        self.assertEqual(count("  ...  "), {})

    def test_usage(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            self.assertEqual(main([]), 2)
        self.assertTrue(err.getvalue().strip())

    def run_cli(self, text, *args):
        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as f:
            f.write(text)
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                code = main([f.name, *args])
        finally:
            os.unlink(f.name)
        return code, out.getvalue().splitlines()

    def test_top(self):
        code, lines = self.run_cli("b a c b a b z", "--top", "2")
        self.assertEqual(code, 0)
        self.assertEqual(lines, ["b\t3", "a\t2"])

    def test_default_ten_and_ties(self):
        text = " ".join(f"w{i:02d}" for i in range(15))
        code, lines = self.run_cli(text)
        self.assertEqual(code, 0)
        self.assertEqual(lines, [f"w{i:02d}\t1" for i in range(10)])


if __name__ == "__main__":
    unittest.main()
