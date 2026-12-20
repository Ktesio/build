#!/usr/bin/env python3
"""Compare base and proposed ktb on identical HEAD records. See dec-v8wsv0."""
import argparse
import json
from pathlib import Path
import runpy
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BENCH = runpy.run_path(str(ROOT / "scripts/bench-recall.py"))
SOURCES = tuple(f"crates/ktesio-{name}/src/" for name in ("context", "embed", "index", "store"))


def retrieval(paths):
    """Include deleted paths too. Records alone must never trigger a second build."""
    return any(path.startswith(SOURCES) or path in {
        "ktesio.toml", "crates/ktesio-model/src/config.rs", "crates/ktesio-model/src/rec_cache.rs",
        "crates/ktesio-cli/src/main.rs", "crates/ktesio-mcp/src/lib.rs",
        "crates/ktesio-model/src/record.rs", "crates/ktesio-model/src/ops.rs",
    } for path in paths)


def compare(before, after):
    if not before or [row[:2] for row in before] != [row[:2] for row in after]:
        raise ValueError("expected identical nonempty live questions and active targets")
    report = {}
    for k in (1, 3, 5):
        old = {i for i, row in enumerate(before, 1) if row[2] and row[2] <= k}
        new = {i for i, row in enumerate(after, 1) if row[2] and row[2] <= k}
        report[k] = dict(base=len(old), candidate=len(new),
                         gained=sorted(new - old), lost=sorted(old - new))
    return report


def regression(report):
    return any(report[k]["candidate"] < report[k]["base"] for k in (1, 5))


def measure(binary, dest, questions):
    BENCH["clone_corpus"](str(ROOT), "HEAD", str(dest))
    sync, _ = BENCH["call"]([str(binary), "sync", "--json"], dest)
    expected = BENCH["expected_embeddings"](dest / "ktesio.toml", None)
    if sync.get("embeddings") != expected:
        raise ValueError(f"{binary} expected {expected}, got {sync.get('embeddings')}")
    targets, lost = BENCH["targets"](dest, {"recall": questions, "pack": []})
    if lost:
        raise ValueError(f"unscorable paired comparison: {lost}")
    return BENCH["measure"](str(binary), dest, targets)["recall"]


def build_base(commit, dest):
    BENCH["clone_corpus"](str(ROOT), commit, str(dest))
    target = dest / "target"
    subprocess.run(["cargo", "build", "--locked", "--release", "--target-dir", target],
                   cwd=dest, check=True)
    return target / "release/ktb"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--baseline", type=Path, help="already-built binary for a local comparison")
    source.add_argument("--base", help="pull request base commit for automatic path selection")
    args = parser.parse_args()
    if args.base is not None:
        if not args.base.strip():
            parser.error("base revision cannot be empty")
        paths = subprocess.check_output(
            ["git", "diff", "--no-renames", "--name-only", "-z", args.base, "HEAD", "--"],
            cwd=ROOT, text=True).split("\0")
        if not retrieval(paths):
            print("No retrieval source changes. Live drift is reported by bench-recall.py.")
            return 0
    questions = json.loads((ROOT / "scripts/bench-recall.json").read_text())["recall"]
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp).resolve()
        base = args.baseline.resolve() if args.baseline else build_base(args.base, folder / "base")
        old = measure(base, folder / "old", questions)
        new = measure(args.candidate.resolve(), folder / "new", questions)
        report = compare(old, new)
        print(json.dumps(report, indent=2))
        for i, (a, b) in enumerate(zip(old, new), 1):
            if a[2] != b[2]:
                print(f"Q{i} {a[0]}: {a[2]} -> {b[2]}")
        if regression(report):
            print("Paired live recall declined at 1 or 5")
            return 1
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
