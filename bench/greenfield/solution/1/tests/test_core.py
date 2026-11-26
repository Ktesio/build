import unittest

from wordfreq.core import count


class Core(unittest.TestCase):
    def test_count(self):
        self.assertEqual(count("Don't stop, don't STOP!"), {"don't": 2, "stop": 2})
