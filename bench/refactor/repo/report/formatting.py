"""Plain-text documents. Each function formats cents the same way, by hand."""


def format_invoice(number: str, lines: list[tuple[str, int]]) -> str:
    out = [f"INVOICE {number}"]
    total = 0
    for name, cents in lines:
        total += cents
        sign = "-" if cents < 0 else ""
        c = abs(cents)
        out.append(f"{name:<20}{sign}{c // 100:,}.{c % 100:02d}")
    sign = "-" if total < 0 else ""
    t = abs(total)
    out.append(f"{'TOTAL':<20}{sign}{t // 100:,}.{t % 100:02d}")
    return "\n".join(out)


def format_receipt(paid_cents: int, change_cents: int) -> str:
    sign = "-" if paid_cents < 0 else ""
    p = abs(paid_cents)
    paid = f"{sign}{p // 100:,}.{p % 100:02d}"
    sign = "-" if change_cents < 0 else ""
    c = abs(change_cents)
    change = f"{sign}{c // 100:,}.{c % 100:02d}"
    return f"PAID {paid}\nCHANGE {change}"


def format_statement(account: str, opening: int, moves: list[int]) -> str:
    out = [f"STATEMENT {account}"]
    bal = opening
    for m in moves:
        bal += m
        sign = "-" if bal < 0 else ""
        b = abs(bal)
        out.append(f"{sign}{b // 100:,}.{b % 100:02d}")
    return "\n".join(out)
