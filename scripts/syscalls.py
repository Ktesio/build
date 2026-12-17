#!/usr/bin/env python3
"""How many file system calls the main commands make per record (Linux).

Runs each command under `strace -f -c` in two generated repos, of 400 and of
4,000 records (bench_records.py), and prints the calls it and its git
processes add for each record more. Start-up, the libraries and the 40 source
files cost the same in both repos, so they drop out. CPU time differs twofold
between runs of one build; these counts do not.

The count must equal its cap in CAPS: over it, the command reads more per
record than it did; under it, lower the cap in the change that cut it.

Usage: syscalls.py path/to/ktb [--records SMALL,LARGE]
Needs strace: apt-get install strace.
SYSCALLS_CAPS, JSON like CAPS, replaces it, for tests.
Exit: 0 ok, 1 a count off its cap or a command that failed.
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile, time

from bench_lines import bench
from bench_records import write_records

# What each kind counts, whichever call the C library picks. `?`: not on every CPU.
KINDS = {"open": ("openat", "?open"), "stat": ("statx", "newfstatat", "fstat", "?stat", "?lstat"), "read": ("read",)}
# {command: {kind: calls per record}}, measured on Linux with ktb 0.0.35 (dec-n9t51z).
CAPS = {
    "status": {"open": 1, "stat": 3, "read": 2},
    "recall <id>": {"open": 1, "stat": 3, "read": 2},
    "sync (no change)": {"open": 0, "stat": 1, "read": 0},
}
# A call made for each record adds a whole one. Less is a buffer read more often.
SLACK = 0.1


def counts(table):
    """{syscall: calls} of `strace -c` output."""
    rows = re.findall(r"^\s*[\d.]+\s+[\d.]+\s+\d+\s+(\d+)\s+(?:\d+\s+)?(\w+)$", table, re.M)
    return {name: int(calls) for calls, name in rows if name != "total"}


def measure(ktb, records, tmp):
    """{command: {kind: calls}} in a repo of `records` records."""
    repo, home = os.path.join(tmp, f"repo-{records}"), os.path.join(tmp, "home")
    os.makedirs(repo)
    os.makedirs(home, exist_ok=True)
    env = {**os.environ, "HOME": home, "KTESIO_HOME": home, "KTESIO_NO_UPDATE_CHECK": "1", "KTESIO_APPS_DIR": home,
           "KTESIO_HF_ENDPOINT": "file:///nonexistent", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_AUTHOR_NAME": "b",
           "GIT_AUTHOR_EMAIL": "b@example.com", "GIT_COMMITTER_NAME": "b", "GIT_COMMITTER_EMAIL": "b@example.com"}

    def run(*cmd):
        p = subprocess.run(cmd, cwd=repo, env=env, capture_output=True, text=True)
        if p.returncode != 0:
            sys.exit(f"{' '.join(cmd)} exited {p.returncode}: {p.stderr}")

    run("git", "init", "-q")
    run(ktb, "init", "--host", "claude", "--json")
    with open(os.path.join(repo, "ktesio.toml"), "a", encoding="utf-8") as f:
        f.write('\n[index]\nmodel = "off"\n')
    dec = write_records(repo, records)
    # An hour old: git reads again a file as new as its index.
    old = time.time() - 3600.5
    for d, dirs, files in os.walk(repo):
        dirs[:] = [x for x in dirs if x != ".git"]
        for f in files:
            os.utime(os.path.join(d, f), (old, old))
    run("git", "add", "-A")
    run("git", "commit", "-qm", "records")
    run(ktb, "sync", "--json")
    trace = "trace=" + ",".join(c for calls in KINDS.values() for c in calls)
    out = {}
    for name, args in (("status", ["status"]), ("recall <id>", ["recall", dec]), ("sync (no change)", ["sync"])):
        table = os.path.join(tmp, "table")
        # Twice: the first run may fill a cache the second one reads.
        for _ in range(2):
            run("strace", "-f", "-c", "-e", trace, "-o", table, ktb, *args, "--json")
        with open(table, encoding="utf-8") as f:
            got = counts(f.read())
        out[name] = {k: sum(got.get(c.lstrip("?"), 0) for c in calls) for k, calls in KINDS.items()}
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ktb")
    ap.add_argument("--records", default="400,4000")
    a = ap.parse_args()
    if not shutil.which("strace"):
        sys.exit("syscalls.py needs strace (Linux): apt-get install strace")
    small, large = sorted(int(n) for n in a.records.split(","))
    caps = json.loads(os.environ.get("SYSCALLS_CAPS") or "null") or CAPS
    with tempfile.TemporaryDirectory(prefix="ktesio-syscalls-") as tmp:
        few, many = (measure(os.path.abspath(a.ktb), n, tmp) for n in (small, large))
    off = []
    for name, calls in many.items():
        for kind, n in calls.items():
            per, cap = (n - few[name][kind]) / (large - small), caps[name][kind]
            print(f"{name}: {few[name][kind]} {kind} calls at {small} records, {n} at {large}: "
                  f"{per:.2f} per record (cap {cap:g})")
            bench(f"{name}: {kind} calls per record", per, "calls")
            if abs(per - cap) > SLACK:
                off.append(f"{name} makes {per:.2f} {kind} calls per record, cap {cap:g}"
                           + (": lower the cap" if per < cap else ""))
    print(*off, sep="\n", end="\n" if off else "")
    return 1 if off else 0


if __name__ == "__main__":
    sys.exit(main())
