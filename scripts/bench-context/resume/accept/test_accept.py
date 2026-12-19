import unittest

from ingest import parse_id, unique_ids


class Resume(unittest.TestCase):
    def test_partial_work(self):
        self.assertEqual(parse_id(" 004 "), 4)
        self.assertIsNone(parse_id("٣"))
        rows = [" 04", "bad", "0", "4", "-2", "٣", "  ", "2"]
        self.assertEqual(unique_ids(iter(rows)), [4, 0, 2])
