"""Plain-text documents."""

from report.money import format_cents


def format_invoice(number: str, lines: list[tuple[str, int]]) -> str:
    out = [f"INVOICE {number}"]
    total = 0
    for name, cents in lines:
        total += cents
        out.append(f"{name:<20}{format_cents(cents)}")
    out.append(f"{'TOTAL':<20}{format_cents(total)}")
    return "\n".join(out)


def format_receipt(paid_cents: int, change_cents: int) -> str:
    return f"PAID {format_cents(paid_cents)}\nCHANGE {format_cents(change_cents)}"


def format_statement(account: str, opening: int, moves: list[int]) -> str:
    out = [f"STATEMENT {account}"]
    bal = opening
    for m in moves:
        bal += m
        out.append(format_cents(bal))
    return "\n".join(out)
