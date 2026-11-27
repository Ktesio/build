#!/usr/bin/env python3
"""Compare workflows on the same fixtures, the same host (Claude Code) and
the same goal text: Ktesio (/kb-build), SpecKit (specify -> plan -> tasks ->
implement), BMAD (spec -> build) and plain Claude Code as a baseline.
Each run starts from a fresh git repo; hidden acceptance tests score it.

  scripts/bench-compare.py KTESIO [--flows ktesio,speckit,bmad,plain] [--only NAME]
                           [--out FILE] [--keep] [--budget-usd N]

Reports per flow and fixture: pass, cost (USD, as Claude Code reports it),
tokens, wall time, model calls. Nothing is published; results stay local."""
import argparse
import json
import os
import shutil
import subprocess
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench")
TOOLS = "Read Edit Write Glob Grep Bash Task Skill SlashCommand mcp__ktesio"
UNATTENDED = (
    " Work unattended: nobody will answer questions. Where a choice is needed, take the "
    "recommended or most reasonable option, note it, and continue to working, tested code."
)


def sh(args, cwd, stdin=None, check=True, timeout=None):
    p = subprocess.run(args, cwd=cwd, input=stdin, capture_output=True, text=True, timeout=timeout)
    if check and p.returncode != 0:
        raise RuntimeError(f"{' '.join(args)} failed ({p.returncode}):\n{p.stdout[-2000:]}\n{p.stderr[-2000:]}")
    return p


def claude(repo, prompt, session=None, timeout=3600):
    args = ["claude", "-p", "--output-format", "json", "--permission-mode", "acceptEdits",
            "--permission-prompts", "none", "--allowedTools", TOOLS]
    if session:
        args += ["--resume", session]
    t0 = time.time()
    p = subprocess.run(args, cwd=repo, input=prompt, capture_output=True, text=True, timeout=timeout)
    try:
        v = json.loads(p.stdout.strip().splitlines()[-1])
    except (json.JSONDecodeError, IndexError):
        v = {"is_error": True, "result": (p.stdout + p.stderr)[-1500:]}
    u = v.get("usage", {})
    return {
        "session": v.get("session_id"),
        "ok": not v.get("is_error", True),
        "usd": v.get("total_cost_usd") or 0.0,
        "tokens": sum(u.get(k, 0) for k in ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")),
        "models": sorted((v.get("modelUsage") or {}).keys()),
        "turns": v.get("num_turns", 0),
        "seconds": round(time.time() - t0, 1),
        "result": (v.get("result") or "")[-400:],
    }


def setup_ktesio(repo, ktesio, spec):
    sh([ktesio, "init", "--host", "claude", "--json"], repo)
    for r in spec.get("records", []):
        args = [ktesio, "record", r["kind"], "--title", r["title"], "--json"]
        for p in r.get("paths", []):
            args += ["--path", p]
        for t in r.get("tags", []):
            args += ["--tag", t]
        if r.get("subject"):
            args += ["--subject", r["subject"]]
        sh(args, repo, stdin=r["body"])


def setup_speckit(repo, ktesio, spec):
    sh(["uvx", "--from", "git+https://github.com/github/spec-kit.git", "specify", "init", "--here",
        "--ai", "claude", "--script", "sh", "--force", "--ignore-agent-tools"], repo, timeout=600)


def setup_bmad(repo, ktesio, spec):
    # BMAD runs from the Claude Code plugin (bmad-method), so nothing is installed in the repo.
    pass


def setup_plain(repo, ktesio, spec):
    pass


def notes(spec):
    """Repo facts every flow gets: the same text the Ktesio flow has as records."""
    rs = spec.get("records", [])
    return "".join(f" Project rule: {r['title']}. {r['body']}" for r in rs)


FLOWS = {
    "ktesio": (setup_ktesio, lambda g, s: [f"/kb-build {g}{UNATTENDED}"]),
    "speckit": (setup_speckit, lambda g, s: [
        f"/speckit.specify {g}{notes(s)}{UNATTENDED}",
        f"/speckit.plan Python standard library only; unittest tests under tests/.{UNATTENDED}",
        f"/speckit.tasks{UNATTENDED}",
        f"/speckit.implement{UNATTENDED}",
    ]),
    "bmad": (setup_bmad, lambda g, s: [
        f"/bmad-method:bmad-spec {g}{notes(s)}{UNATTENDED}",
        f"/bmad-method:bmad-build Implement the spec you just wrote, with tests.{UNATTENDED}",
    ]),
    "plain": (setup_plain, lambda g, s: [f"{g}{notes(s)} Add tests and run them.{UNATTENDED}"]),
}


def one(ktesio, flow, name, keep):
    fx = os.path.join(BENCH, name)
    spec = json.load(open(os.path.join(fx, "fixture.json")))
    tmp = tempfile.mkdtemp(prefix=f"kc-{flow}-{name}-")
    repo = os.path.join(tmp, "repo")
    shutil.copytree(os.path.join(fx, "repo"), repo)
    for a in (["init", "-q"], ["config", "user.email", "bench@example.com"], ["config", "user.name", "bench"],
              ["add", "-A"], ["commit", "-qm", "start", "--allow-empty"]):
        sh(["git", *a], repo)
    setup, steps = FLOWS[flow]
    res = {"flow": flow, "name": name, "calls": [], "error": ""}
    try:
        setup(repo, ktesio, spec)
        sh(["git", "add", "-A"], repo)
        sh(["git", "commit", "-qm", f"{flow} setup", "--allow-empty"], repo)
        session = None
        for prompt in steps(spec["goal"], spec):
            c = claude(repo, prompt, session)
            res["calls"].append(c)
            session = c["session"] or session
            if not c["ok"]:
                break
    except (RuntimeError, subprocess.TimeoutExpired) as e:
        res["error"] = str(e)[-1500:]
    shutil.copytree(os.path.join(fx, "accept"), os.path.join(repo, "accept"), dirs_exist_ok=True)
    acc = sh(spec["accept"].split(), repo, check=False)
    res.update({
        "pass": acc.returncode == 0 and not res["error"],
        "usd": round(sum(c["usd"] for c in res["calls"]), 4),
        "tokens": sum(c["tokens"] for c in res["calls"]),
        "seconds": round(sum(c["seconds"] for c in res["calls"]), 1),
        "turns": sum(c["turns"] for c in res["calls"]),
        "models": sorted({m for c in res["calls"] for m in c["models"]}),
    })
    if acc.returncode != 0:
        res["accept_output"] = (acc.stdout + acc.stderr)[-1200:]
    if flow == "ktesio":
        db = os.path.join(repo, ".ktesio/cache/index.db")
        if os.path.exists(db):
            import sqlite3
            c = sqlite3.connect(db)
            res["ktesio_outcomes"] = list(c.execute("select task, tier, pass, first_try, tokens, usd, model from outcomes"))
    if keep:
        res["dir"] = repo
    else:
        shutil.rmtree(tmp, ignore_errors=True)
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ktesio")
    ap.add_argument("--flows", default="ktesio,speckit,bmad,plain")
    ap.add_argument("--only")
    ap.add_argument("--out")
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--budget-usd", type=float, default=20.0, help="stop starting new runs past this total")
    a = ap.parse_args()
    ktesio = os.path.abspath(a.ktesio)
    names = sorted(d for d in os.listdir(BENCH) if os.path.isfile(os.path.join(BENCH, d, "fixture.json")))
    if a.only:
        names = [n for n in names if n == a.only]
    results, spent = [], 0.0
    for name in names:
        for flow in a.flows.split(","):
            if spent >= a.budget_usd:
                print(f"budget of ${a.budget_usd} reached; skipping {flow}/{name}")
                continue
            r = one(ktesio, flow, name, a.keep)
            spent += r["usd"]
            results.append(r)
            print(f"{name:<11} {flow:<8} {'PASS' if r['pass'] else 'FAIL'}  ${r['usd']:<8.3f} {r['tokens']:>9} tok  {r['seconds']:>7} s  {','.join(r['models'])}")
            if a.out:
                json.dump(results, open(a.out, "w"), indent=1)
    print(f"total ${spent:.2f}")
    flows = sorted({r["flow"] for r in results})
    print("\nflow      pass  usd      tokens     seconds")
    for f in flows:
        rs = [r for r in results if r["flow"] == f]
        print(f"{f:<9} {sum(r['pass'] for r in rs)}/{len(rs)}   {sum(r['usd'] for r in rs):<8.3f} {sum(r['tokens'] for r in rs):<10} {sum(r['seconds'] for r in rs):.0f}")


if __name__ == "__main__":
    main()
