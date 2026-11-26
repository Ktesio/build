#!/usr/bin/env python3
"""Cold-start budget: median wall time of `ktesio status --json` in a fresh
Ktesio repo must stay under 20 ms. Usage: cold-start.py <path-to-ktesio>"""
import os, statistics, subprocess, sys, tempfile, time

BUDGET_MS, RUNS = 20.0, 50
exe = os.path.abspath(sys.argv[1])
with tempfile.TemporaryDirectory() as d:
    os.mkdir(os.path.join(d, ".git"))
    env = {"PATH": os.path.dirname(exe), "HOME": d}
    subprocess.run([exe, "init", "--host", "claude,codex"], cwd=d, env=env, check=True, stdout=subprocess.DEVNULL)
    times = []
    for cmd in (["status", "--json"], ["--version"]):
        for _ in range(RUNS):
            t = time.perf_counter()
            subprocess.run([exe, *cmd], cwd=d, env=env, check=True, stdout=subprocess.DEVNULL)
            times.append(((time.perf_counter() - t) * 1000, cmd[0]))
status = sorted(t for t, c in times if c == "status")
med, p95 = statistics.median(status), status[int(len(status) * 0.95) - 1]
print(f"ktesio status: median {med:.2f} ms, p95 {p95:.2f} ms (budget {BUDGET_MS} ms)")
size = os.path.getsize(exe)
print(f"binary: {size / 1e6:.2f} MB")
sys.exit(0 if med < BUDGET_MS else 1)
