import sys

from wordfreq.core import count

USAGE = "usage: wordfreq FILE [--top N]"


def main(argv: list[str]) -> int:
    if not argv:
        print(USAGE, file=sys.stderr)
        return 2
    top = 10
    if len(argv) >= 3 and argv[1] == "--top":
        top = int(argv[2])
    with open(argv[0], encoding="utf-8") as f:
        counts = count(f.read())
    for w, n in sorted(counts.items(), key=lambda x: (-x[1], x[0]))[:top]:
        print(f"{w}\t{n}")
    return 0
