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


def uvx():
    """The real uvx: a mise shim has no version outside the folders that pin one
    (the fixtures run in a temp dir), so resolve it from this repo."""
    p = subprocess.run(["mise", "which", "uvx"], cwd=ROOT, capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 and p.stdout.strip() else "uvx"


REAL_CLAUDE = shutil.which("claude") or "claude"

# Stands in for `claude` on PATH inside a run, so the `claude -p` calls that
# `ktesio run` makes are counted and capped like the flow's own calls: each one
# gets what is left of the run's budget, and none starts once it is spent.
SHIM = r"""#!/usr/bin/env python3
import json, os, subprocess, sys
led = os.environ["KC_LEDGER"]
d = json.load(open(led))
left = d["cap"] - d["outer"] - sum(d["nested"])
if left <= 0:
    print(json.dumps({"type": "result", "subtype": "error_max_budget_usd", "is_error": True,
                      "result": "benchmark budget reached", "total_cost_usd": 0}))
    sys.exit(1)
args = [os.environ["KC_REAL_CLAUDE"], *sys.argv[1:]]
if "-p" in args or "--print" in args:
    args += ["--max-budget-usd", f"{max(left, 0.01):.2f}"]
p = subprocess.run(args, stdin=sys.stdin, capture_output=True, text=True)
usd, tok = 0.0, 0
for line in reversed(p.stdout.splitlines()):
    try:
        v = json.loads(line)
    except ValueError:
        continue
    if isinstance(v, dict) and v.get("type") == "result":
        usd = v.get("total_cost_usd") or 0.0
        u = v.get("usage") or {}
        tok = sum(u.get(k, 0) for k in ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"))
        break
import fcntl
with open(led, "r+") as f:
    fcntl.flock(f, fcntl.LOCK_EX)
    d = json.load(f)
    d["nested"].append(usd)
    d["nested_tokens"] = d.get("nested_tokens", 0) + tok
    f.seek(0); f.truncate(); json.dump(d, f)
sys.stdout.write(p.stdout)
sys.stderr.write(p.stderr)
sys.exit(p.returncode)
"""


def make_bin(tmp, ktesio, cap):
    """A bin folder for one run: `ktesio` is the binary under test (Bash and the
    MCP server find it by that name), `uv` and `uvx` are the real ones (mise
    shims have no version in a temp dir) and `claude` is the counting shim."""
    b = os.path.join(tmp, "bin")
    os.makedirs(b, exist_ok=True)
    os.symlink(ktesio, os.path.join(b, "ktesio"))
    for tool in ("uv", "uvx"):
        p = subprocess.run(["mise", "which", tool], cwd=ROOT, capture_output=True, text=True)
        if p.returncode == 0 and p.stdout.strip():
            os.symlink(p.stdout.strip(), os.path.join(b, tool))
    with open(os.path.join(b, "claude"), "w") as f:
        f.write(SHIM)
    os.chmod(os.path.join(b, "claude"), 0o755)
    led = os.path.join(tmp, "ledger.json")
    json.dump({"cap": cap, "outer": 0.0, "nested": []}, open(led, "w"))
    return b, led


def ledger(led):
    return json.load(open(led))


def claude(repo, prompt, bindir, led, session=None, timeout=3600):
    """One outer call. Its budget is the run's cap less everything spent in the
    run so far, the nested `ktesio run` calls included."""
    d = ledger(led)
    left = d["cap"] - d["outer"] - sum(d["nested"])
    # Only the repo's own MCP servers (Ktesio's, for that flow): the user's
    # connectors are not part of any flow and would only add context and risk.
    args = [REAL_CLAUDE, "-p", "--output-format", "json", "--permission-mode", "acceptEdits",
            "--permission-prompts", "none", "--allowedTools", TOOLS, "--strict-mcp-config",
            "--max-budget-usd", f"{max(left, 0.01):.2f}"]
    mcp = os.path.join(repo, ".mcp.json")
    if os.path.exists(mcp):
        args += ["--mcp-config", mcp]
    if session:
        args += ["--resume", session]
    env = dict(os.environ, PATH=bindir + os.pathsep + os.environ.get("PATH", ""),
               KC_LEDGER=led, KC_REAL_CLAUDE=REAL_CLAUDE)
    t0 = time.time()
    p = subprocess.run(args, cwd=repo, input=prompt, capture_output=True, text=True, timeout=timeout, env=env)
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


# Pinned so every fixture runs the same SpecKit.
SPECKIT_REF = os.environ.get("KC_SPECKIT_REF", "")


def setup_speckit(repo, ktesio, spec):
    # An installed `specify` (uv tool install) runs as is; otherwise uvx fetches it.
    if shutil.which("specify"):
        cmd = ["specify"]
    else:
        src = "git+https://github.com/github/spec-kit.git" + (f"@{SPECKIT_REF}" if SPECKIT_REF else "")
        cmd = [uvx(), "--from", src, "specify"]
    sh([*cmd, "init", "--here",
        "--ai", "claude", "--script", "sh", "--force", "--ignore-agent-tools"], repo, timeout=600)


# A local BMAD install to copy the framework scripts from. Hekma's renderer
# (installer 6.12.4) renders the plugin's (6.13.0-next) bmad-build templates;
# bite-mcp's older one halts on their {{.name}} syntax.
BMAD_SRC = os.environ.get("KC_BMAD_SRC", os.path.expanduser("~/dev/ktesio/oss/hekma/_bmad"))
BMAD_CONFIG = """[core]
project_name = "bench"
document_output_language = "English"
output_folder = "{project-root}/_bmad-output"

[modules.bmm]
user_skill_level = "intermediate"
planning_artifacts = "{project-root}/_bmad-output/planning-artifacts"
implementation_artifacts = "{project-root}/_bmad-output/implementation-artifacts"
project_knowledge = "{project-root}/docs"
"""


def setup_bmad(repo, ktesio, spec):
    """bmad-method:bmad-build needs {repo}/_bmad/scripts/render_skill.py, which
    the plugin does not create. Copy only the framework scripts and write a
    neutral config: no config.user.toml, custom files, manifests, render cache
    or anything else that holds another project's content."""
    dst = os.path.join(repo, "_bmad")
    shutil.copytree(os.path.join(BMAD_SRC, "scripts"), os.path.join(dst, "scripts"),
                    ignore=shutil.ignore_patterns("tests", "__pycache__"))
    with open(os.path.join(dst, "config.toml"), "w") as f:
        f.write(BMAD_CONFIG)


def setup_plain(repo, ktesio, spec):
    pass


def tooling(flow, ktesio):
    """What each flow ran with, so a result can be traced to its versions."""
    if flow == "ktesio":
        return os.path.basename(ktesio)
    if flow == "bmad":
        man = os.path.join(BMAD_SRC, "_config", "manifest.yaml")
        ver = next((l.split(":", 1)[1].strip() for l in open(man) if "version:" in l), "?") if os.path.exists(man) else "?"
        plug = subprocess.run(["sh", "-c", "cat ~/.claude/plugins/synced/*/bmad-method/.claude-plugin/plugin.json 2>/dev/null"],
                              capture_output=True, text=True).stdout
        try:
            pv = json.loads(plug.split("}\n{")[0] if plug.count('"name"') > 1 else plug).get("version", "?")
        except ValueError:
            pv = "?"
        return f"bmad-method plugin {pv}; _bmad scripts from {BMAD_SRC} (installer {ver})"
    if flow == "speckit":
        return f"spec-kit {SPECKIT_REF}"
    return "claude code"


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


def one(ktesio, flow, name, keep, budget):
    fx = os.path.join(BENCH, name)
    spec = json.load(open(os.path.join(fx, "fixture.json")))
    tmp = tempfile.mkdtemp(prefix=f"kc-{flow}-{name}-")
    repo = os.path.join(tmp, "repo")
    shutil.copytree(os.path.join(fx, "repo"), repo)
    for a in (["init", "-q"], ["config", "user.email", "bench@example.com"], ["config", "user.name", "bench"],
              ["add", "-A"], ["commit", "-qm", "start", "--allow-empty"]):
        sh(["git", *a], repo)
    bindir, led = make_bin(tmp, ktesio, budget)
    setup, steps = FLOWS[flow]
    res = {"flow": flow, "name": name, "tooling": tooling(flow, ktesio), "calls": [], "error": ""}
    try:
        setup(repo, ktesio, spec)
        sh(["git", "add", "-A"], repo)
        sh(["git", "commit", "-qm", f"{flow} setup", "--allow-empty"], repo)
        session = None
        for prompt in steps(spec["goal"], spec):
            d = ledger(led)
            if d["cap"] - d["outer"] - sum(d["nested"]) <= 0:
                res["error"] = "budget reached"
                break
            c = claude(repo, prompt, bindir, led, session)
            d = ledger(led)
            d["outer"] += c["usd"]
            json.dump(d, open(led, "w"))
            res["calls"].append(c)
            session = c["session"] or session
            if not c["ok"]:
                break
    except (RuntimeError, subprocess.TimeoutExpired) as e:
        res["error"] = str(e)[-1500:]
    shutil.copytree(os.path.join(fx, "accept"), os.path.join(repo, "accept"), dirs_exist_ok=True)
    acc = sh(spec["accept"].split(), repo, check=False)
    ld = ledger(led)
    nested = ld["nested"]
    res.update({
        "pass": acc.returncode == 0 and not res["error"],
        # Everything the run cost: its own calls plus the nested `claude -p`
        # calls (`ktesio run`), which Claude Code's total does not include.
        "usd": round(sum(c["usd"] for c in res["calls"]) + sum(nested), 4),
        "nested_usd": round(sum(nested), 4),
        "nested_calls": len(nested),
        "tokens": sum(c["tokens"] for c in res["calls"]) + ld.get("nested_tokens", 0),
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
    ap.add_argument("--budget-usd", type=float, default=20.0, help="hard cap on the total, nested ktesio runs included")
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
            r = one(ktesio, flow, name, a.keep, a.budget_usd - spent)
            spent += r["usd"]
            results.append(r)
            print(f"{name:<11} {flow:<8} {'PASS' if r['pass'] else 'FAIL'}  ${r['usd']:<8.3f} (nested ${r['nested_usd']:.3f}) {r['tokens']:>9} tok  {r['seconds']:>7} s  {','.join(r['models'])}")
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
