"""The generated record set that cold-start.py, bench-pack.py and bench-scale.py
time ktb on.

The records are generated, not copied from this repo: a fixed count and fixed
text keep the figures comparable across changes, while this repo's own records
grow with every PR (dec-ghxnrr)."""
import os

RECORDS = 400
WORDS = ("index record verify commit branch slice intent check status recall pack sync cache "
         "model ranking budget review lane task tier host decision lesson folder files git").split()


def rid(prefix, n):
    """A valid record id: the kind's prefix and six id characters."""
    abc = "0123456789abcdefghjkmnpqrstvwxyz"
    s = ""
    for _ in range(6):
        s, n = abc[n % 32] + s, n // 32
    return f"{prefix}-{s}"


def text(n, words):
    return " ".join(WORDS[(n * 7 + i * 3) % len(WORDS)] for i in range(words))


def put(root, kind, id_, title, front, body):
    path = os.path.join(root, ".ktesio", kind, f"{id_}.md")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(f'+++\nid = "{id_}"\nkind = "{kind[:-1]}"\ntitle = "{title}"\n'
                f'created = "2026-12-01"\n{front}+++\n\n{body}\n')


def write_records(root, n=RECORDS):
    """`n` records in this repo's mix, plus the 40 small `src/m<i>.rs`
    files their paths name: 40% intents with three acceptance checks, 54%
    decisions that implement one (every tenth restates the one before), 4%
    assumptions and 2% lessons, each about a kilobyte. Returns a decision id."""
    os.makedirs(os.path.join(root, "src"), exist_ok=True)
    for i in range(40):
        with open(os.path.join(root, "src", f"m{i}.rs"), "w", encoding="utf-8") as f:
            f.write(f"pub fn f{i}() -> u32 {{ {i} }}\n")
    n_int, n_asm, n_les = n * 40 // 100, n * 4 // 100, n * 2 // 100
    n_dec = n - n_int - n_asm - n_les
    ints = [rid("int", 1000 + i) for i in range(n_int)]
    for i, id_ in enumerate(ints):
        acs = "\n".join(f"- ac{a}: {text(i + a, 30)}." for a in (1, 2, 3))
        put(root, "intents", id_, f"Intent {i}: {text(i, 6)}",
            f'paths = ["src/m{i % 40}.rs"]\ntags = ["{WORDS[i % len(WORDS)]}"]\n',
            f"{text(i, 90)}.\n\nOut of scope: {text(i + 1, 20)}.\n\n{acs}")
    decs = [rid("dec", 5000 + i) for i in range(n_dec)]
    for i, id_ in enumerate(decs):
        links = [f'"implements:{ints[i % n_int]}"']
        sup = f'supersedes = ["{decs[i - 1]}"]\n' if i % 10 == 9 else ""
        put(root, "decisions", id_, f"Decision {i}: {text(i, 8)}",
            f'links = [{", ".join(links)}]\n{sup}paths = ["src/m{i % 40}.rs"]\n',
            f"{text(i, 120)}.\n\nWhy: {text(i + 2, 30)}.\n\nNot chosen: {text(i + 3, 30)}.")
    for i in range(n_asm):
        put(root, "assumptions", rid("asm", 9000 + i), f"Assumption {i}",
            f'paths = ["src/m{i % 40}.rs"]\nconfidence = 0.8\nleash = 50\n', f"{text(i, 40)}.\n\nAssumed: yes")
    for i in range(n_les):
        put(root, "lessons", rid("les", 9500 + i), f"Lesson {i}: {text(i, 6)}",
            'paths = ["src"]\n', f"{text(i, 60)}.\n\nDo instead: {text(i + 4, 30)}.")
    return decs[n_dec // 2]
