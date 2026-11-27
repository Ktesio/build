"""Accounts and transfers. Amounts are integer cents; balances never go
below zero except for the "bank" account, which funds the others."""

from dataclasses import dataclass, field


class LedgerError(Exception):
    pass


@dataclass(frozen=True)
class Entry:
    ref: str
    src: str
    dst: str
    cents: int


@dataclass
class Ledger:
    balances: dict[str, int] = field(default_factory=lambda: {"bank": 0})
    history: list[Entry] = field(default_factory=list)

    def open(self, account: str) -> None:
        if account in self.balances:
            raise LedgerError(f"account {account} exists")
        self.balances[account] = 0

    def balance(self, account: str) -> int:
        if account not in self.balances:
            raise LedgerError(f"no account {account}")
        return self.balances[account]

    def transfer(self, src: str, dst: str, cents: int, ref: str) -> Entry:
        if not isinstance(cents, int) or isinstance(cents, bool) or cents <= 0:
            raise LedgerError("cents must be a positive integer")
        for a in (src, dst):
            if a not in self.balances:
                raise LedgerError(f"no account {a}")
        if src == dst:
            raise LedgerError("source and destination are the same")
        if any(e.ref == ref for e in self.history):
            raise LedgerError(f"duplicate ref {ref}")
        if src != "bank" and self.balances[src] < cents:
            raise LedgerError("insufficient funds")
        self.balances[src] -= cents
        self.balances[dst] += cents
        e = Entry(ref, src, dst, cents)
        self.history.append(e)
        return e

    def refund(self, ref: str) -> Entry:
        if ref.startswith("refund:"):
            raise LedgerError("cannot refund a refund")
        orig = next((e for e in self.history if e.ref == ref), None)
        if orig is None:
            raise LedgerError(f"no transfer {ref}")
        rref = f"refund:{ref}"
        if any(e.ref == rref for e in self.history):
            raise LedgerError(f"{ref} is already refunded")
        if orig.dst != "bank" and self.balances[orig.dst] < orig.cents:
            raise LedgerError("insufficient funds to refund")
        self.balances[orig.dst] -= orig.cents
        self.balances[orig.src] += orig.cents
        e = Entry(rref, orig.dst, orig.src, orig.cents)
        self.history.append(e)
        return e
