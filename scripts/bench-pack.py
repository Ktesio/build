#!/usr/bin/env python3
"""Budget: a context pack builds in under a second on a 100k-line repo.

Assembles a repo of at least 100k lines from the crate sources in the cargo
registry (present after any build), indexes it, then times `ktb pack`
end to end (process start, incremental sync, pack) for a few tasks.

Then it adds the 400 generated records cold-start.py times (bench_records.py)
and prints two more lines, measured only (nothing fails on them yet): a
`ktb sync` with nothing to do, and 8 `ktb recall --text` calls started at
once, next to one call alone. Where Python has no `resource` module (Windows),
both lines say "CPU n/a" and the pack budget still holds.

Usage: bench-pack.py path/to/ktb [min_lines]
BENCH_PACK_MODEL sets `[index] model` in the bench repo (default: ktb's own),
BENCH_PACK_RUNS the runs of the no-change sync (default 5).
"""
import os, shutil, subprocess, sys, tempfile, time, json, glob, statistics

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench_lines import bench as bench_line  # noqa: E402
from bench_records import RECORDS, text, write_records  # noqa: E402

try:
    import resource
except ImportError:
    resource = None

EXT = (".rs", ".ts", ".tsx", ".js", ".py", ".go", ".java", ".cs", ".kt")
BUDGET_MS = 1000
PARALLEL = 8
# Fixed queries in the records' own words, so the batch searches the same text every run.
QUERIES = [text(i * 5, 4) for i in range(PARALLEL)]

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
    """User plus system seconds of every child this process has waited for;
    None without `resource`."""
    if resource is None:
        return None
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
        if c is not None:
            used.append((cpu() - c) * 1000)
        if out["files"] or out["removed"] or out["records"]:
            sys.exit(f"sync found changes in a repo with none: {out}")
    return statistics.median(wall), statistics.median(used) if used else None

def recall_batch(repo, ktesio, env, queries):
    """Wall milliseconds until every query's `ktb recall --text` has answered,
    all started at once, and the CPU milliseconds they used together (None
    without `resource`). Every call is waited for, and any still running is
    killed, before a failure is reported, so none outlives the temp repo."""
    c, t, procs, errs = cpu(), time.perf_counter(), [], []
    try:
        for q in queries:
            procs.append(subprocess.Popen([ktesio, "recall", "--text", q, "--json"], cwd=repo, env=env,
                                          stdout=subprocess.DEVNULL, stderr=subprocess.PIPE))
        errs = [p.communicate()[1] for p in procs]
    finally:
        for p in procs:
            if p.poll() is None:
                p.kill()
                p.wait()
    wall = (time.perf_counter() - t) * 1000
    used = None if c is None else (cpu() - c) * 1000
    for q, p, err in zip(queries, procs, errs):
        if p.returncode != 0:
            sys.exit(f"recall --text {q!r} exited {p.returncode}: {err.decode(errors='replace')}")
    return wall, used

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
    bench_line("cold index: wall", cold, "ms")
    bench_line("worst pack: wall", worst, "ms")

    # A fixed set of 400 generated records, committed and synced, so the lines
    # below load as many records as a real repo does and stay comparable across
    # changes. Measured only: nothing fails on them yet.
    write_records(repo)
    run("git", "add", "-A")
    run("git", "commit", "-qm", "records")
    run(ktesio, "sync", "--json")
    runs = int(os.environ.get("BENCH_PACK_RUNS") or 5)
    wall, used = sync_no_change(repo, ktesio, env, runs)
    if used is not None:
        bench_line("sync (no change): CPU", used, "ms")
    used = "CPU n/a" if used is None else f"{used:.0f} ms CPU"
    print(f"sync (no change): median {wall:.0f} ms wall, {used}, "
          f"{runs} runs, {RECORDS} records (measured only)")
    one = statistics.median(recall_batch(repo, ktesio, env, [q])[0] for q in QUERIES)
    batch, used = recall_batch(repo, ktesio, env, QUERIES)
    bench_line(f"{PARALLEL} parallel recall --text: wall", batch, "ms")
    if used is not None:
        bench_line(f"{PARALLEL} parallel recall --text: CPU", used, "ms")
    used = "CPU n/a" if used is None else f"{used:.0f} ms CPU in all"
    print(f"{PARALLEL} parallel recall --text: {batch:.0f} ms wall for the batch, "
          f"{used}, one call alone {one:.0f} ms (measured only)")
    if worst >= BUDGET_MS:
        sys.exit(1)

main()
