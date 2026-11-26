import unittest

from ledger import Ledger, LedgerError


class Transfers(unittest.TestCase):
    def setUp(self):
        self.l = Ledger()
        self.l.open("alice")
        self.l.open("bob")
        self.l.transfer("bank", "alice", 1000, "fund-1")

    def test_transfer_moves_cents(self):
        self.l.transfer("alice", "bob", 250, "t-1")
        self.assertEqual((self.l.balance("alice"), self.l.balance("bob")), (750, 250))

    def test_rejects_bad_amounts(self):
        for bad in (0, -5, 1.5, True):
            with self.assertRaises(LedgerError):
                self.l.transfer("alice", "bob", bad, f"bad-{bad}")

    def test_insufficient_funds(self):
        with self.assertRaises(LedgerError):
            self.l.transfer("bob", "alice", 1, "t-2")

    def test_duplicate_ref(self):
        self.l.transfer("alice", "bob", 1, "t-3")
        with self.assertRaises(LedgerError):
            self.l.transfer("alice", "bob", 1, "t-3")
