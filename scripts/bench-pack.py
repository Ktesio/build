#!/usr/bin/env python3
"""M1 budget: a context pack builds in under a second on a 100k-line repo.

Assembles a repo of at least 100k lines from the crate sources in the cargo
registry (present after any build), indexes it, then times `ktesio pack`
end to end (process start, incremental sync, pack) for a few tasks.

Usage: bench-pack.py path/to/ktesio [min_lines]
"""
import os, shutil, subprocess, sys, tempfile, time, json, glob

EXT = (".rs", ".ts", ".tsx", ".js", ".py", ".go", ".java", ".cs", ".kt")
BUDGET_MS = 1000

def lines(d):
    n = 0
    for root, _, fs in os.walk(d):
        for f in fs:
            if f.endswith(EXT):
                try:
                    with open(os.path.join(root, f), "rb") as fh:
                        n += fh.read().count(b"\n")
                except OSError:
                    pass
    return n

def main():
    ktesio = os.path.abspath(sys.argv[1])
    want = int(sys.argv[2]) if len(sys.argv) > 2 else 100_000
    srcs = sorted(glob.glob(os.path.expanduser("~/.cargo/registry/src/*/*/")))
    # Prefer big, real crates; skip generated binding crates.
    sized = sorted(((lines(s), s) for s in srcs if "-sys-" not in s and "windows" not in s), reverse=True)
    repo = tempfile.mkdtemp(prefix="ktesio-bench-")
    total = 0
    for n, s in sized:
        if total >= want:
            break
        # A realistic mix: several mid-size crates, not one giant one.
        if n < 2000 or n > 60_000:
            continue
        shutil.copytree(s, os.path.join(repo, os.path.basename(s.rstrip("/"))), symlinks=True)
        total += n
    if total < want:
        sys.exit(f"only {total} lines of source in the cargo registry; need {want}")
    env = dict(os.environ, GIT_AUTHOR_NAME="b", GIT_AUTHOR_EMAIL="b@b", GIT_COMMITTER_NAME="b", GIT_COMMITTER_EMAIL="b@b")
    run = lambda *a: subprocess.run(a, cwd=repo, env=env, check=True, capture_output=True, text=True).stdout
    run("git", "init", "-q")
    run("git", "add", "-A")
    run("git", "commit", "-qm", "bench")
    run(ktesio, "init", "--host", "claude", "--json")
    t = time.perf_counter()
    out = json.loads(run(ktesio, "sync", "--json"))
    cold = (time.perf_counter() - t) * 1000
    print(f"repo: {total} lines, {out['files']} files, {out['symbols']} symbols, {out['edges']} edges")
    print(f"cold index: {cold:.0f} ms (embeddings {out['embeddings']})")
    tasks = [
        "Speed up parsing of large inputs and add a benchmark",
        "Fix the error message when a config value has the wrong type",
        "Add a builder option to limit memory use",
        "Make iteration over items parallel where it is safe",
        "Refactor the public API docs for the main entry type",
    ]
    worst = 0
    for task in tasks:
        for attempt in ("new", "cached"):
            t = time.perf_counter()
            p = json.loads(run(ktesio, "pack", task, "--json"))
            ms = (time.perf_counter() - t) * 1000
            worst = max(worst, ms)
            print(f"  pack {attempt:6} {ms:6.1f} ms wall, {p['ms']:4d} ms inside, ~{p['tokens']} tokens, {len(p['files'])} files  {task[:40]}")
    # An edit since the last sync: pack re-syncs the changed file first.
    victim = next(os.path.join(r, f) for r, _, fs in os.walk(repo) for f in fs if f.endswith(".rs"))
    with open(victim, "a") as fh:
        fh.write("\n// touched\n")
    t = time.perf_counter()
    run(ktesio, "pack", tasks[0], "--json")
    ms = (time.perf_counter() - t) * 1000
    worst = max(worst, ms)
    print(f"  pack after edit {ms:6.1f} ms wall")
    shutil.rmtree(repo, ignore_errors=True)
    print(f"worst pack: {worst:.0f} ms (budget {BUDGET_MS} ms)")
    if worst >= BUDGET_MS:
        sys.exit(1)

main()
