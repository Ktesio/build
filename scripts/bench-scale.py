#!/usr/bin/env python3
"""How the main commands' CPU time and memory grow with the repo.

Each command runs at a small and at larger sizes of two generated repos: one
with more and more records (bench_records.py) and 40 source files, one with
more and more source files that use each other's symbols, the smallest record
set, and a fresh `git worktree` of it. Prints the median CPU (user plus
system) and the largest peak memory of each command at each size, then every
ratio: a command's CPU over its CPU at the smallest size, and the first sync
of a new worktree over the first sync of the repo. Unix only.

On Linux a child's peak memory starts at the script's own, so the last line
says which peaks are no figure of ktb's: those at the floor.

Usage: bench-scale.py path/to/ktb [--tier pr|full] [--model SPEC] [--runs N]
                      [--records N,N] [--files N,N]
  --tier pr    400 and 2,000 records, 500 and 5,000 files (the default)
  --tier full  up to 10,000 records and 50,000 files
  --records, --files  the sizes, smallest first, in place of the tier's
  --model SPEC  `[index] model`; "off", the default, needs no network
BENCH_SCALE_RATIO_LIMIT sets one limit for every ratio, and
BENCH_SCALE_PEAK_LIMIT_MB one for every peak, for tests.
Exit: 0 ok, 1 a ratio at or over its limit in LIMITS, a peak at or over its
limit in PEAK_LIMITS_MB, or a command that failed.
"""
import argparse, json, os, shutil, statistics, subprocess, sys, tempfile

from bench_lines import bench
from bench_records import text, write_records

TIERS = {"pr": ([400, 2000], [500, 5000]), "full": ([400, 2000, 10_000], [1000, 10_000, 50_000])}
# {ratio name: limit}, a name being what a `ratio` line prints before its colon.
# Linux CI measured 0.15x and 0.13x with the model off (dec-tbrb4j, dec-xsqfbk).
LIMITS = {
    "sync (new worktree) / sync (first), 5000 files": 0.5,
    "sync (new worktree) / sync (first), 50000 files": 0.5,
} if sys.platform == "linux" else {}
# {"command, size axis": MB}, for the platform CI measures (dec-5zr3bq). 1.25
# times the 31.6 MB CI's runner prints. Linux containers on a Mac read 44 to 48 MB.
PEAK_LIMITS_MB = {"sync (first), 5000 files": 40} if sys.platform == "linux" else {}
# ru_maxrss in a megabyte: bytes on macOS, kilobytes elsewhere.
RSS_UNIT = 1e6 if sys.platform == "darwin" else 1e3


def write_sources(root, n):
    """`n` source files under lib/, half Rust and half Python, 200 a folder:
    three exported symbols each, and calls into three other files."""
    for i in range(n):
        uses = [(i * 7 + k * 13 + 1) % n for k in range(3)]
        d = os.path.join(root, "lib", f"d{i // 200}")
        os.makedirs(d, exist_ok=True)
        if i % 2:
            calls = "\n".join(f"    load_item_{u}(size)" for u in uses)
            src = (f'"""Module {i}: {text(i, 12)}."""\n\n\nclass Item{i}:\n    """{text(i, 8)}."""\n\n\n'
                   f"def load_item_{i}(size):\n{calls}\n    return size\n\n\ndef save_item_{i}(size):\n    return size\n")
        else:
            calls = "\n".join(f"    load_item_{u}(size);" for u in uses)
            src = (f"//! Module {i}: {text(i, 12)}.\n\n/// {text(i, 8)}.\npub struct Item{i};\n\n"
                   f"pub fn load_item_{i}(size: u32) -> u32 {{\n{calls}\n    size\n}}\n\n"
                   f"pub fn save_item_{i}(size: u32) -> u32 {{\n    size\n}}\n")
        with open(os.path.join(d, f"f{i}.{'py' if i % 2 else 'rs'}"), "w", encoding="utf-8") as f:
            f.write(src)


class Bench:
    def __init__(self, ktb, tmp, model, runs):
        self.ktb, self.tmp, self.model, self.runs = ktb, tmp, model, runs
        self.over = False  # a peak over its limit
        self.figures = {}  # (axis, size, command) -> [(cpu ms, peak MB)]
        home = os.path.join(tmp, "home")
        os.makedirs(home)
        self.env = {**os.environ, "KTESIO_NO_UPDATE_CHECK": "1", "KTESIO_APPS_DIR": home,
                    "GIT_CONFIG_GLOBAL": os.devnull, "GIT_AUTHOR_NAME": "b", "GIT_AUTHOR_EMAIL": "b@example.com",
                    "GIT_COMMITTER_NAME": "b", "GIT_COMMITTER_EMAIL": "b@example.com"}
        if model == "off":  # A model needs the caller's model cache; nothing else does.
            self.env.update(HOME=home, KTESIO_HOME=os.path.join(home, ".ktesio"), KTESIO_HF_ENDPOINT="file:///nonexistent")

    def git(self, cwd, *args):
        subprocess.run(["git", *args], cwd=cwd, env=self.env, check=True, stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL)

    def ktb_run(self, cwd, *args):
        """One `ktb ARGS --json`: CPU milliseconds, peak MB (git's included) and the reply."""
        with tempfile.TemporaryFile(dir=self.tmp) as out, tempfile.TemporaryFile(dir=self.tmp) as err:
            p = subprocess.Popen([self.ktb, *args, "--json"], cwd=cwd, env=self.env, stdin=subprocess.DEVNULL,
                                 stdout=out, stderr=err)
            _, status, use = os.wait4(p.pid, 0)
            p.returncode = os.waitstatus_to_exitcode(status)
            out.seek(0)
            err.seek(0)
            # `check` exits 1 when it finds drift, with its reply.
            if p.returncode != 0 and (args[0], p.returncode) != ("check", 1):
                sys.exit(f"ktb {' '.join(args)} exited {p.returncode}: {err.read().decode(errors='replace')}")
            reply = json.loads(out.read())
        return (use.ru_utime + use.ru_stime) * 1000, use.ru_maxrss / RSS_UNIT, reply

    def floor(self):
        """The lowest peak this script can read: what a ktb that does nothing shows."""
        p = subprocess.Popen([self.ktb, "--version"], stdout=subprocess.DEVNULL)
        _, _, use = os.wait4(p.pid, 0)
        p.returncode = 0
        return use.ru_maxrss / RSS_UNIT

    def time(self, at, command, cwd, *args):
        cpu, peak, reply = self.ktb_run(cwd, *args)
        self.figures.setdefault((*at, command), []).append((cpu, peak))
        return reply

    def repo(self, records, files):
        """A committed repo with ktb set up and nothing indexed yet, and a decision's id."""
        repo = tempfile.mkdtemp(dir=self.tmp)
        self.git(repo, "init", "-q")
        self.git(repo, "config", "gc.auto", "0")
        self.ktb_run(repo, "init", "--host", "claude")
        with open(os.path.join(repo, "ktesio.toml"), "a", encoding="utf-8") as f:
            f.write(f'\n[index]\nmodel = "{self.model}"\n')
        dec = write_records(repo, records)
        write_sources(repo, files)
        self.git(repo, "add", "-A")
        self.git(repo, "commit", "-qm", "fixture")
        return repo, dec

    def first_sync(self, at, repo, files):
        for _ in range(min(self.runs, 3)):
            shutil.rmtree(os.path.join(repo, ".ktesio", "cache"), ignore_errors=True)
            got = self.time(at, "sync (first)", repo, "sync")["files"]
            if got < files:
                sys.exit(f"the first sync indexed {got} files of {files}")

    def reads(self, at, repo):
        """The commands that read records and index and change nothing."""
        for i in range(self.runs):
            self.time(at, "status", repo, "status")
            self.time(at, "recall --text", repo, "recall", "--text", text(i * 5, 4))
            self.time(at, "check", repo, "check")
            self.time(at, "digest --peek", repo, "digest", "--peek")
            got = self.time(at, "sync (no change)", repo, "sync")
            if got["files"] or got["removed"] or got["records"]:
                sys.exit(f"sync found changes in a repo with none: {got}")

    def records(self, n):
        at = ("records", n)
        repo, dec = self.repo(n, 0)
        self.first_sync(at, repo, 0)
        self.reads(at, repo)
        for _ in range(self.runs):
            if dec not in json.dumps(self.time(at, "recall <id>", repo, "recall", dec)):
                sys.exit(f"recall {dec} did not return it")
        shutil.rmtree(repo)

    def files(self, n, records):
        at = ("files", n)
        repo, _ = self.repo(records, n)
        self.first_sync(at, repo, n)
        self.reads(at, repo)
        edited = os.path.join(repo, "lib", "d0", "f0.rs")

        def edit(i):
            with open(edited, "a", encoding="utf-8") as f:
                f.write(f"// edit {i}\n")

        for i in range(self.runs):
            edit(i)
            got = self.time(at, "sync (one edit)", repo, "sync")["files"]
            if got != 1:
                sys.exit(f"a sync after one edit read {got} files")
            self.time(at, "pack (new)", repo, "pack", f"{text(i, 6)} {i}")
            edit(f"{i} again")
            self.time(at, "pack (one edit)", repo, "pack", f"{text(i, 6)} {i}")
        for _ in range(min(self.runs, 3)):
            tree = os.path.join(self.tmp, "tree")
            self.git(repo, "worktree", "add", "-q", "--detach", tree)
            self.time(at, "status (new worktree)", tree, "status")
            self.time(at, "sync (new worktree)", tree, "sync")
            self.git(repo, "worktree", "remove", "--force", tree)
        shutil.rmtree(repo)

    def cpu(self, axis, n, command):
        return statistics.median(c for c, _ in self.figures[(axis, n, command)])

    def show(self, axis, n):
        """Print the figures of one size as soon as it is measured."""
        on = "" if self.model == "off" else ", model on"
        for a, size, command in list(self.figures):
            if (a, size) != (axis, n):
                continue
            cpu, peak = self.cpu(a, n, command), max(m for _, m in self.figures[(a, n, command)])
            limit = float(os.environ.get("BENCH_SCALE_PEAK_LIMIT_MB") or
                          PEAK_LIMITS_MB.get(f"{command}, {n} {a}{on}", "inf"))
            over = peak >= limit
            self.over = self.over or over
            note = "" if limit == float("inf") else f" (limit {limit:g} MB{', OVER' if over else ''})"
            print(f"{n} {a}: {command} median {cpu:.1f} ms CPU, peak {peak:.1f} MB{note}")
            bench(f"{command}, {n} {a}{on}: CPU", cpu, "ms")
            bench(f"{command}, {n} {a}{on}: peak memory", peak, "MB")
        sys.stdout.flush()

    def ratios(self):
        """{name: CPU ratio}, as LIMITS names them."""
        out = {}
        for axis, n, command in self.figures:
            small = min(s for a, s, _ in self.figures if a == axis)
            if n > small:
                out[f"{command}, {n} {axis} / {small}"] = self.cpu(axis, n, command) / self.cpu(axis, small, command)
            if command == "sync (new worktree)":
                out[f"{command} / sync (first), {n} {axis}"] = \
                    self.cpu(axis, n, command) / self.cpu(axis, n, "sync (first)")
        return out


def main():
    sizes = lambda s: sorted(int(n) for n in s.split(","))
    ap = argparse.ArgumentParser()
    ap.add_argument("ktb")
    ap.add_argument("--tier", choices=TIERS, default="pr")
    ap.add_argument("--records", type=sizes)
    ap.add_argument("--files", type=sizes)
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--model", default="off")
    a = ap.parse_args()
    if not hasattr(os, "wait4"):
        sys.exit("bench-scale.py reads CPU and memory with os.wait4, which this platform lacks")
    records, files = a.records or TIERS[a.tier][0], a.files or TIERS[a.tier][1]
    tmp = tempfile.mkdtemp(prefix="ktesio-scale-")
    try:
        b = Bench(os.path.abspath(a.ktb), tmp, a.model, a.runs)
        for n in records:
            b.records(n)
            b.show("records", n)
        for n in files:
            b.files(n, records[0])
            b.show("files", n)
        floor = b.floor()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    forced, ok = os.environ.get("BENCH_SCALE_RATIO_LIMIT"), not b.over
    for name, ratio in b.ratios().items():
        limit = float(forced) if forced else LIMITS.get(name)
        over = limit is not None and ratio >= limit
        ok = ok and not over
        note = "measured only" if limit is None else f"limit {limit:g}x{', OVER' if over else ''}"
        print(f"ratio {name}: {ratio:.2f}x ({note})")
    print(f"peak memory floor: {floor:.1f} MB")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
