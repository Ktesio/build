import pathlib
import unittest

from report.formatting import format_invoice, format_receipt, format_statement
from report.money import format_cents


class Accept(unittest.TestCase):
    def test_helper(self):
        self.assertEqual([format_cents(c) for c in (0, 5, -5, 100, -123456789)], ["0.00", "0.05", "-0.05", "1.00", "-1,234,567.89"])

    def test_no_duplication_left(self):
        src = pathlib.Path("report/formatting.py").read_text()
        self.assertNotIn("% 100", src)
        self.assertNotIn("// 100", src)
        self.assertIn("format_cents", src)

    def test_behaviour_unchanged(self):
        self.assertEqual(format_receipt(1005, -5), "PAID 10.05\nCHANGE -0.05")
        self.assertEqual(format_statement("a", 100, [-150, 7]), "STATEMENT a\n-0.50\n-0.43")
        self.assertTrue(format_invoice("1", [("x", 1)]).endswith("TOTAL               0.01"))
