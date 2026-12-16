#!/usr/bin/env python3
"""Cold-start budget: median wall time of `ktb status --json` in a fresh
Ktesio repo must stay under 20 ms. Usage: cold-start.py <path-to-ktesio>

It also times `status` and `recall <id>` in a repo with 400 records and prints
their median CPU time. The `status` figure must stay under 30 ms CPU, or
80 ms on macOS, where the same work costs three to five times the CPU
(COLD_START_CPU_LIMIT_MS overrides it, for tests); `recall <id>` is measured
only (dec-ghxnrr). Last comes the size of the binary, under 28 MB on Linux and
measured only elsewhere (COLD_START_SIZE_LIMIT_MB overrides it). COLD_START_RUNS sets the runs per command (default 50).
Where Python has no `resource` module (Windows), it skips that line and keeps
the 20 ms check."""
import os, statistics, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench_lines import bench  # noqa: E402
from bench_records import RECORDS, write_records  # noqa: E402

try:
    import resource
except ImportError:
    resource = None

BUDGET_MS, RUNS = 20.0, int(os.environ.get("COLD_START_RUNS") or 50)
CPU_LIMIT_MS = float(os.environ.get("COLD_START_CPU_LIMIT_MS")
                     or (80 if sys.platform == "darwin" else 30))
# 10% over the 25.34 MB CI built on 2026-12-13 (dec-5zr3bq).
SIZE_LIMIT_MB = float(os.environ.get("COLD_START_SIZE_LIMIT_MB")
                      or (28 if sys.platform == "linux" else "inf"))
exe = os.path.abspath(sys.argv[1])
# An instrumented ktb (cargo llvm-cov) writes its profile where this says, not into the test repo.
PROFILE = {k: os.environ[k] for k in ("LLVM_PROFILE_FILE",) if k in os.environ}


def run(cmd, cwd, env):
    """Wall and CPU (user + system) milliseconds of one run; CPU is None without `resource`."""
    before = resource.getrusage(resource.RUSAGE_CHILDREN) if resource else None
    t = time.perf_counter()
    out = subprocess.run([exe, *cmd], cwd=cwd, env=env, check=True, stdout=subprocess.PIPE).stdout
    wall = (time.perf_counter() - t) * 1000
    cpu = None
    if resource:
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpu = (after.ru_utime - before.ru_utime + after.ru_stime - before.ru_stime) * 1000
    return wall, cpu, out


with tempfile.TemporaryDirectory() as d:
    os.mkdir(os.path.join(d, ".git"))
    env = {"PATH": os.path.dirname(exe), "HOME": d, **PROFILE}
    subprocess.run([exe, "init", "--host", "claude,codex"], cwd=d, env=env, check=True, stdout=subprocess.DEVNULL)
    times = []
    for cmd in (["status", "--json"], ["--version"]):
        for _ in range(RUNS):
            times.append((run(cmd, d, env)[0], cmd[0]))
status = sorted(t for t, c in times if c == "status")
med, p95 = statistics.median(status), status[max(int(len(status) * 0.95) - 1, 0)]
print(f"ktb status: median {med:.2f} ms, p95 {p95:.2f} ms (budget {BUDGET_MS} ms)")
bench("status, empty repo: wall", med, "ms")

# A git repo with RECORDS records, committed and synced with embeddings off.
cpu_ok = True
if resource is None:
    print(f"{RECORDS} records: skipped (no resource module on this platform)")
else:
    with tempfile.TemporaryDirectory(prefix="ktesio-cold-") as d:
        big, home = os.path.join(d, "repo"), os.path.join(d, "home")
        os.mkdir(big)
        os.mkdir(home)
        env = {"PATH": os.environ.get("PATH", ""), "HOME": home, "KTESIO_NO_UPDATE_CHECK": "1",
               "KTESIO_APPS_DIR": home, "KTESIO_HF_ENDPOINT": "file:///nonexistent", "GIT_CONFIG_GLOBAL": os.devnull,
               "GIT_AUTHOR_NAME": "b", "GIT_AUTHOR_EMAIL": "b@example.com",
               "GIT_COMMITTER_NAME": "b", "GIT_COMMITTER_EMAIL": "b@example.com", **PROFILE}
        git = lambda *a: subprocess.run(["git", *a], cwd=big, env=env, check=True, stdout=subprocess.DEVNULL)
        git("init", "-q")
        run(["init", "--host", "claude"], big, env)
        with open(os.path.join(big, "ktesio.toml"), "a", encoding="utf-8") as f:
            f.write('\n[index]\nmodel = "off"\n')
        target = write_records(big)
        git("add", "-A")
        git("commit", "-qm", "records")
        run(["sync", "--json"], big, env)
        cpu = {}
        for name, cmd in (("status", ["status", "--json"]), ("recall <id>", ["recall", target, "--json"])):
            runs = [run(cmd, big, env) for _ in range(RUNS)]
            if cmd[0] == "recall" and target.encode() not in runs[0][2]:
                sys.exit(f"recall {target} did not return it")
            cpu[name] = statistics.median(c for _, c, _ in runs)
    cpu_ok = cpu["status"] < CPU_LIMIT_MS
    print(f"{RECORDS} records: status median {cpu['status']:.1f} ms CPU "
          f"(limit {CPU_LIMIT_MS:g} ms{'' if cpu_ok else ', OVER'}), "
          f"recall <id> median {cpu['recall <id>']:.1f} ms CPU (measured only)")
    for name, ms in cpu.items():
        bench(f"{name}, {RECORDS} records: CPU", ms, "ms")
size = os.path.getsize(exe) / 1e6
size_ok = size < SIZE_LIMIT_MB
limit = "measured only" if SIZE_LIMIT_MB == float("inf") else f"limit {SIZE_LIMIT_MB:g} MB{'' if size_ok else ', OVER'}"
print(f"binary: {size:.2f} MB ({limit})")
bench("binary size", size, "MB")
sys.exit(0 if med < BUDGET_MS and cpu_ok and size_ok else 1)
