import unittest

from ledger import Ledger, LedgerError


class Refunds(unittest.TestCase):
    def setUp(self):
        self.l = Ledger()
        self.l.open("alice")
        self.l.open("bob")
        self.l.transfer("bank", "alice", 1000, "fund")
        self.l.transfer("alice", "bob", 300, "t1")

    def test_refund_reverses(self):
        e = self.l.refund("t1")
        self.assertEqual((self.l.balance("alice"), self.l.balance("bob")), (1000, 0))
        self.assertEqual((e.ref, e.src, e.dst, e.cents), ("refund:t1", "bob", "alice", 300))
        self.assertEqual(self.l.history[-1], e)

    def test_twice_unknown_and_refund_of_refund(self):
        self.l.refund("t1")
        for ref in ("t1", "nope", "refund:t1"):
            with self.assertRaises(LedgerError):
                self.l.refund(ref)

    def test_insufficient(self):
        self.l.open("carol")
        self.l.transfer("bob", "carol", 300, "t2")
        with self.assertRaises(LedgerError):
            self.l.refund("t1")
        self.assertEqual(self.l.balance("bob"), 0)

    def test_refund_to_bank(self):
        l = Ledger()
        l.open("dan")
        l.transfer("bank", "dan", 50, "f")
        l.refund("f")
        self.assertEqual((l.balance("dan"), l.balance("bank")), (0, 0))
