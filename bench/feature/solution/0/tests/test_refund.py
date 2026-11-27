import unittest

from ledger import Ledger, LedgerError


class Refund(unittest.TestCase):
    def test_refund(self):
        l = Ledger()
        l.open("a")
        l.transfer("bank", "a", 10, "f")
        l.refund("f")
        self.assertEqual(l.balance("a"), 0)
        with self.assertRaises(LedgerError):
            l.refund("f")
