#!/usr/bin/env python3
"""End-to-end benchmark: each fixture in bench/ starts as a fresh git repo,
gets `ktesio init`, a plan (tasks and calls only; Ktesio picks every tier,
model and effort), `ktesio run`, then hidden acceptance tests.

  scripts/bench-e2e.py KTESIO [--host claude|codex|solution] [--only NAME] [--out FILE] [--keep]

--host solution runs bench/solve.py instead of a model (zero tokens), which
is how CI checks the harness and the run loop."""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench")


def sh(args, cwd, stdin=None, check=True, env=None):
    p = subprocess.run(args, cwd=cwd, input=stdin, capture_output=True, text=True, env=env)
    if check and p.returncode != 0:
        raise SystemExit(f"{' '.join(args)} failed ({p.returncode}):\n{p.stdout}\n{p.stderr}")
    return p


def one(ktesio, name, host, keep):
    fx = os.path.join(BENCH, name)
    spec = json.load(open(os.path.join(fx, "fixture.json")))
    tmp = tempfile.mkdtemp(prefix=f"kb-{name}-")
    repo = os.path.join(tmp, "repo")
    shutil.copytree(os.path.join(fx, "repo"), repo)
    git = lambda *a: sh(["git", *a], repo)
    git("init", "-q")
    git("config", "user.email", "bench@example.com")
    git("config", "user.name", "bench")
    git("add", "-A")
    git("commit", "-qm", "start", "--allow-empty")
    k = lambda *a, **kw: sh([ktesio, *a], repo, **kw)
    k("init", "--host", "claude" if host == "solution" else host, "--json")
    if host == "solution":
        with open(os.path.join(repo, "ktesio.toml"), "a") as f:
            f.write(f'\n[run]\ncmd = "python3 {os.path.join(BENCH, "solve.py")} {fx}"\n')
    for r in spec.get("records", []):
        args = ["record", r["kind"], "--title", r["title"], "--json"]
        for p in r.get("paths", []):
            args += ["--path", p]
        for t in r.get("tags", []):
            args += ["--tag", t]
        if r.get("subject"):
            args += ["--subject", r["subject"]]
        k(*args, stdin=r["body"])
    git("add", "-A")
    git("commit", "-qm", "ktesio init")
    t0 = time.time()
    plan = json.loads(k("plan", "--json", stdin=json.dumps(spec["plan"])).stdout)
    if plan.get("card"):
        raise SystemExit(f"{name}: plan asks questions; a benchmark plan must not:\n{plan['card']}")
    run_args = ["run", plan["slice"], "--json"] + (["--host", host] if host != "solution" else [])
    p = k(*run_args, check=False)
    try:
        run = json.loads(p.stdout)
    except json.JSONDecodeError:
        raise SystemExit(f"{name}: ktesio run failed:\n{p.stdout}\n{p.stderr}")
    wall = time.time() - t0
    shutil.copytree(os.path.join(fx, "accept"), os.path.join(repo, "accept"))
    acc = sh(spec["accept"].split(), repo, check=False)
    res = {
        "name": name,
        "host": host,
        "pass": bool(run["pass"]) and acc.returncode == 0,
        "run_pass": run["pass"],
        "accept_pass": acc.returncode == 0,
        "planned": [t["tier"] for t in plan["tasks"]],
        "calls": [c["policy"] for c in plan["calls"]],
        "tasks": [
            {"id": t["id"], "status": t["status"], "tiers": [a["tier"] for a in t["attempts"]], "models": [a["model"] for a in t["attempts"]]}
            for t in run["tasks"]
        ],
        "attempts": sum(len(t["attempts"]) for t in run["tasks"]),
        "tokens": run["tokens"],
        "usd": round(run["usd"], 4),
        "usd_partial": run["usd_partial"],
        "seconds": round(wall, 1),
        "commits": int(git("rev-list", "--count", "HEAD").stdout.strip()) - 2,
    }
    if acc.returncode != 0:
        res["accept_output"] = (acc.stdout + acc.stderr)[-1500:]
    if keep:
        res["dir"] = repo
    else:
        shutil.rmtree(tmp, ignore_errors=True)
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ktesio")
    ap.add_argument("--host", default="claude")
    ap.add_argument("--only")
    ap.add_argument("--out")
    ap.add_argument("--keep", action="store_true")
    a = ap.parse_args()
    ktesio = os.path.abspath(a.ktesio)
    names = sorted(d for d in os.listdir(BENCH) if os.path.isfile(os.path.join(BENCH, d, "fixture.json")))
    if a.only:
        names = [n for n in names if n == a.only]
    results = []
    for n in names:
        r = one(ktesio, n, a.host, a.keep)
        results.append(r)
        tiers = " ".join("/".join(t["tiers"]) or "-" for t in r["tasks"])
        cost = f"${r['usd']:.3f}{'+' if r['usd_partial'] and r['usd'] else ''}" if r["usd"] or not r["usd_partial"] else "n/a"
        print(f"{n:<11} {'PASS' if r['pass'] else 'FAIL'}  tiers {tiers:<28} attempts {r['attempts']:<2} tokens {r['tokens']:<8} {cost:<9} {r['seconds']} s")
        if not r["pass"]:
            print(r.get("accept_output", json.dumps(r["tasks"], indent=1)))
    if a.out:
        json.dump(results, open(a.out, "w"), indent=1)
    sys.exit(0 if all(r["pass"] for r in results) else 1)


if __name__ == "__main__":
    main()
