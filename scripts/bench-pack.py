#!/usr/bin/env python3
"""Budget: a context pack builds in under a second on a 100k-line repo.

Assembles a repo of at least 100k lines from the crate sources in the cargo
registry (present after any build), indexes it, then times `ktb pack`
end to end (process start, incremental sync, pack) for a few tasks.

Then it adds this repo's own records and prints two more lines, measured only
(nothing fails on them yet): a `ktb sync` with nothing to do, and 8
`ktb recall --text` calls started at once, next to one call alone.

Usage: bench-pack.py path/to/ktb [min_lines]
BENCH_PACK_MODEL sets `[index] model` in the bench repo (default: ktb's own),
BENCH_PACK_RUNS the runs of the no-change sync (default 5).
"""
import os, shutil, subprocess, sys, tempfile, time, json, glob, resource, statistics

EXT = (".rs", ".ts", ".tsx", ".js", ".py", ".go", ".java", ".cs", ".kt")
BUDGET_MS = 1000
PARALLEL = 8
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
KINDS = ("intents", "decisions", "assumptions", "questions", "lessons", "contracts", "controls")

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

def cpu():
    """User plus system seconds of every child this process has waited for."""
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return r.ru_utime + r.ru_stime

def sync_no_change(repo, ktesio, env, runs):
    """Wall and CPU milliseconds of each `ktb sync` when nothing changed."""
    wall, used = [], []
    for _ in range(runs):
        c, t = cpu(), time.perf_counter()
        out = json.loads(subprocess.run([ktesio, "sync", "--json"], cwd=repo, env=env, check=True,
                                        capture_output=True, text=True).stdout)
        wall.append((time.perf_counter() - t) * 1000)
        used.append((cpu() - c) * 1000)
        if out["files"] or out["removed"] or out["records"]:
            sys.exit(f"sync found changes in a repo with none: {out}")
    return statistics.median(wall), statistics.median(used)

def recall_batch(repo, ktesio, env, queries):
    """Wall milliseconds until every query's `ktb recall --text` has answered,
    all started at once, and the CPU milliseconds they used together."""
    c, t = cpu(), time.perf_counter()
    procs = [subprocess.Popen([ktesio, "recall", "--text", q, "--json"], cwd=repo, env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) for q in queries]
    for q, p in zip(queries, procs):
        out, err = p.communicate()
        if p.returncode != 0:
            sys.exit(f"recall --text {q!r} exited {p.returncode}: {err.decode(errors='replace')}")
    return (time.perf_counter() - t) * 1000, (cpu() - c) * 1000

def main():
    ktesio = os.path.abspath(sys.argv[1])
    want = int(sys.argv[2]) if len(sys.argv) > 2 else 100_000
    cargo = os.environ.get("CARGO_HOME") or os.path.expanduser("~/.cargo")
    srcs = sorted(glob.glob(os.path.join(cargo, "registry", "src", "*", "*", "")))
    # Prefer big, real crates; skip generated binding crates.
    sized = sorted(((lines(s), s) for s in srcs if "-sys-" not in s and "windows" not in s), reverse=True)
    repo = tempfile.mkdtemp(prefix="ktesio-bench-")
    try:
        bench(ktesio, want, sized, repo)
    finally:
        shutil.rmtree(repo, ignore_errors=True)

def bench(ktesio, want, sized, repo):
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
    if os.environ.get("BENCH_PACK_MODEL"):
        with open(os.path.join(repo, "ktesio.toml"), "a", encoding="utf-8") as fh:
            fh.write(f'\n[index]\nmodel = "{os.environ["BENCH_PACK_MODEL"]}"\n')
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
    print(f"worst pack: {worst:.0f} ms (budget {BUDGET_MS} ms)")

    # This repo's own records, committed and synced, so the lines below load as
    # many records as a real repo does. Measured only: nothing fails on them yet.
    records = 0
    for kind in KINDS:
        src = os.path.join(ROOT, ".ktesio", kind)
        if os.path.isdir(src):
            shutil.copytree(src, os.path.join(repo, ".ktesio", kind), dirs_exist_ok=True)
            records += sum(f.endswith(".md") for f in os.listdir(src))
    run("git", "add", "-A")
    run("git", "commit", "-qm", "records")
    run(ktesio, "sync", "--json")
    runs = int(os.environ.get("BENCH_PACK_RUNS") or 5)
    wall, used = sync_no_change(repo, ktesio, env, runs)
    print(f"sync (no change): median {wall:.0f} ms wall, {used:.0f} ms CPU, "
          f"{runs} runs, {records} records (measured only)")
    with open(os.path.join(ROOT, "scripts", "bench-recall.json"), encoding="utf-8") as fh:
        queries = [q for q, _ in json.load(fh)["recall"][:PARALLEL]]
    one = statistics.median(recall_batch(repo, ktesio, env, [q])[0] for q in queries)
    wall, used = recall_batch(repo, ktesio, env, queries)
    print(f"{PARALLEL} parallel recall --text: {wall:.0f} ms wall for the batch, "
          f"{used:.0f} ms CPU in all, one call alone {one:.0f} ms (measured only)")
    if worst >= BUDGET_MS:
        sys.exit(1)

main()
