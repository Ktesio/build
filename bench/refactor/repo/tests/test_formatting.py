import unittest

from report.formatting import format_invoice, format_receipt, format_statement


class Formatting(unittest.TestCase):
    def test_invoice(self):
        self.assertEqual(
            format_invoice("7", [("tea", 350), ("refund", -1200), ("big", 123456789)]),
            "INVOICE 7\ntea                 3.50\nrefund              -12.00\nbig                 1,234,567.89\nTOTAL               1,234,559.39",
        )

    def test_receipt(self):
        self.assertEqual(format_receipt(1005, -5), "PAID 10.05\nCHANGE -0.05")

    def test_statement(self):
        self.assertEqual(format_statement("a", 100, [-150, 7]), "STATEMENT a\n-0.50\n-0.43")
