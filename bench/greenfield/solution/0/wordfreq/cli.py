import sys

USAGE = "usage: wordfreq FILE [--top N]"


def main(argv: list[str]) -> int:
    if not argv:
        print(USAGE, file=sys.stderr)
        return 2
    return 0
