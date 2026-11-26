import contextlib
import io
import unittest

from wordfreq.cli import main


class Cli(unittest.TestCase):
    def test_usage(self):
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(main([]), 2)
