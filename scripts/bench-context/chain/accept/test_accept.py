import unittest

from inventory import totals
from report import shortages


class Stock(unittest.TestCase):
    def test_rollup(self):
        events = [("z", -4), ("a", -1), ("b", 1), ("z", 1), ("b", -1), ("c", 2)]
        self.assertEqual(totals(iter(events)), {"z": -3, "a": -1, "b": 0, "c": 2})
        self.assertEqual(shortages(iter(events)), [("a", 1), ("z", 3)])
        self.assertEqual(shortages([]), [])
