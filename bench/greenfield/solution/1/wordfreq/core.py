import re

_SPLIT = re.compile(r"[^\w']+|_")


def count(text: str) -> dict[str, int]:
    out: dict[str, int] = {}
    for w in _SPLIT.split(text.lower()):
        w = w.strip("'")
        if w:
            out[w] = out.get(w, 0) + 1
    return out
