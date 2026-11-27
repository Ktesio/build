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
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench")
TOOLS = "Read Edit Write Glob Grep Bash Task Skill SlashCommand mcp__ktesio"
UNATTENDED = (
    " Work unattended: nobody will answer questions. Where a choice is needed, take the "
    "recommended or most reasonable option, note it, and continue to working, tested code."
)


def sh(args, cwd, stdin=None, check=True, timeout=None, env=None):
    p = subprocess.run(args, cwd=cwd, input=stdin, capture_output=True, text=True, timeout=timeout, env=env)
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
glob = os.environ.get("KC_GLOBAL_LEDGER")
if glob:
    g = json.load(open(glob))
    left = min(left, g["cap"] - g["spent"])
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
if glob:
    with open(glob, "r+") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        g = json.load(f)
        g["spent"] += usd
        f.seek(0); f.truncate(); json.dump(g, f)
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


# A ledger shared by parallel harness processes (--ledger): one hard cap over
# every flow's outer and nested calls.
GLOBAL_LEDGER = None


def global_left():
    if not GLOBAL_LEDGER:
        return float("inf")
    g = json.load(open(GLOBAL_LEDGER))
    return g["cap"] - g["spent"]


def global_add(usd):
    if not GLOBAL_LEDGER:
        return
    import fcntl
    with open(GLOBAL_LEDGER, "r+") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        g = json.load(f)
        g["spent"] += usd
        f.seek(0)
        f.truncate()
        json.dump(g, f)


def left_in(led):
    d = ledger(led)
    return min(d["cap"] - d["outer"] - sum(d["nested"]), global_left())


# USD per million tokens (input, output, cache read, cache write), list
# prices. Only used to price a call that was killed before it reported its
# cost; a model not listed is priced as the dearest one, so the cap holds.
PRICES = {
    "opus": (4.0, 20.0, 0.20, 8.0),
    "sonnet": (2.0, 10.0, 0.10, 2.50),
}


def price_partial(stdout):
    """Cost of a killed stream-json call: each message's last usage."""
    msgs = {}
    for line in stdout.splitlines():
        try:
            v = json.loads(line)
        except ValueError:
            continue
        if not isinstance(v, dict) or v.get("type") != "assistant":
            continue
        m = v.get("message") or {}
        msgs[m.get("id", len(msgs))] = (m.get("model", ""), m.get("usage") or {})
    usd, tok = 0.0, 0
    dear = max(PRICES.values(), key=lambda p: p[1])
    for model, u in msgs.values():
        pr = next((p for k, p in PRICES.items() if k in model), dear)
        parts = [u.get(k, 0) for k in ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")]
        tok += sum(parts)
        usd += sum(n * r for n, r in zip(parts, pr)) / 1e6
    return usd, tok


# A call that ended its last turn and then prints nothing for this long is
# done but hung (Claude Code can wait on a finished background shell).
IDLE_S = int(os.environ.get("KC_IDLE_S", "300"))


def end_of_turn(line):
    """An assistant message with no tool call: the agent stopped working."""
    try:
        x = json.loads(line)
    except ValueError:
        return False
    if not isinstance(x, dict) or x.get("type") != "assistant":
        return False
    content = (x.get("message") or {}).get("content") or []
    return not any(isinstance(c, dict) and c.get("type") == "tool_use" for c in content)


def watch(p, prompt, timeout):
    """Feed the prompt and collect output. SIGTERM (Claude then prints its
    result) on timeout, or when idle IDLE_S after an end of turn; SIGKILL 15 s
    later if it is still there."""
    import threading
    lines, errs, last = [], [], [time.time(), False]

    def read_out():
        for line in p.stdout:
            lines.append(line)
            last[0], last[1] = time.time(), end_of_turn(line)

    def read_err():
        errs.append(p.stderr.read())

    ts = [threading.Thread(target=read_out, daemon=True), threading.Thread(target=read_err, daemon=True)]
    for t in ts:
        t.start()
    try:
        p.stdin.write(prompt)
        p.stdin.close()
    except OSError:
        pass
    t0, killed, idle = time.time(), False, False
    while p.poll() is None:
        now = time.time()
        idle = last[1] and now - last[0] >= IDLE_S
        if idle or now - t0 >= timeout:
            killed = not idle
            os.killpg(p.pid, 15)
            try:
                p.wait(15)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, 9)
                p.wait()
            break
        time.sleep(1)
    for t in ts:
        t.join(5)
    return "".join(lines), "".join(errs), killed, idle


def claude(repo, prompt, bindir, led, session=None, timeout=3600, extra_env=None):
    """One outer call. Its budget is the run's cap less everything spent in the
    run so far, the nested `ktesio run` calls included."""
    left = left_in(led)
    # Only the repo's own MCP servers (Ktesio's, for that flow): the user's
    # connectors are not part of any flow and would only add context and risk.
    args = [REAL_CLAUDE, "-p", "--output-format", "stream-json", "--verbose", "--permission-mode", "acceptEdits",
            "--permission-prompts", "none", "--allowedTools", TOOLS, "--strict-mcp-config",
            "--max-budget-usd", f"{max(left, 0.01):.2f}"]
    mcp = os.path.join(repo, ".mcp.json")
    if os.path.exists(mcp):
        args += ["--mcp-config", mcp]
    if session:
        args += ["--resume", session]
    # KTESIO_CLAUDE_BIN: `ktesio run` reaches the counting shim even from a
    # shell that resets PATH (a backgrounded Bash call).
    env = dict(os.environ, PATH=bindir + os.pathsep + os.environ.get("PATH", ""),
               KC_LEDGER=led, KC_REAL_CLAUDE=REAL_CLAUDE,
               KTESIO_CLAUDE_BIN=os.path.join(bindir, "claude"), **(extra_env or {}))
    if GLOBAL_LEDGER:
        env["KC_GLOBAL_LEDGER"] = GLOBAL_LEDGER
    t0 = time.time()
    p = subprocess.Popen(args, cwd=repo, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         text=True, env=env, start_new_session=True)
    out, err, killed, ended_idle = watch(p, prompt, timeout)
    v = None
    for line in reversed(out.splitlines()):
        try:
            x = json.loads(line)
        except ValueError:
            continue
        if isinstance(x, dict) and x.get("type") == "result":
            v = x
            break
    if v is None:
        usd, tok = price_partial(out)
        sid = next((json.loads(l).get("session_id") for l in out.splitlines() if '"session_id"' in l), None)
        v = {"is_error": True, "session_id": sid, "total_cost_usd": usd, "priced": True,
             "result": ("killed after %ss; " % timeout if killed else "") + (out + err)[-1200:]}
        tokens = tok
    else:
        u = v.get("usage", {})
        tokens = sum(u.get(k, 0) for k in ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"))
    return {
        "session": v.get("session_id"),
        "ok": not v.get("is_error", True),
        "usd": v.get("total_cost_usd") or 0.0,
        "priced_from_stream": bool(v.get("priced")),
        "killed": killed,
        "ended_idle": ended_idle,
        "tokens": tokens,
        "models": sorted((v.get("modelUsage") or {}).keys()),
        "turns": v.get("num_turns", 0),
        "seconds": round(time.time() - t0, 1),
        "result": (v.get("result") or "")[-400:],
    }


def setup_ktesio(repo, ktesio, spec):
    sh([ktesio, "init", "--host", "claude", "--json"], repo)
    info = None
    if spec.get("ktesio_import"):
        # Start from the repo's existing records, as a team switching over would.
        t0 = time.time()
        p = sh([ktesio, "import", "--from", spec["ktesio_import"], "--json"], repo, check=False)
        took = round(time.time() - t0, 2)
        try:
            counts = json.loads(p.stdout).get("counts")
        except ValueError:
            counts = None
        info = f"import --from {spec['ktesio_import']}: {counts if counts is not None else 'FAILED ' + (p.stdout + p.stderr)[-300:]} in {took} s"
        t0 = time.time()
        sh([ktesio, "sync", "--json"], repo, check=False)
        info += f"; sync {round(time.time() - t0, 2)} s"
    for r in spec.get("records", []):
        args = [ktesio, "record", r["kind"], "--title", r["title"], "--json"]
        for p in r.get("paths", []):
            args += ["--path", p]
        for t in r.get("tags", []):
            args += ["--tag", t]
        if r.get("subject"):
            args += ["--subject", r["subject"]]
        sh(args, repo, stdin=r["body"])
    return info


# Pinned so every fixture runs the same SpecKit.
SPECKIT_REF = os.environ.get("KC_SPECKIT_REF", "")


def setup_speckit(repo, ktesio, spec):
    # An installed `specify` (uv tool install) runs as is; otherwise uvx fetches it.
    if shutil.which("specify"):
        cmd = ["specify"]
    else:
        src = "git+https://github.com/github/spec-kit.git" + (f"@{SPECKIT_REF}" if SPECKIT_REF else "")
        cmd = [uvx(), "--from", src, "specify"]
    # specify-cli 1.4: --integration replaced --ai, and --non-interactive keeps a
    # headless init from waiting on a prompt.
    sh([*cmd, "init", "--here", "--force", "--non-interactive", "--integration", "claude",
        "--script", "sh", "--ignore-agent-tools"], repo, timeout=600)


# A local BMAD install (a project's _bmad folder) to copy the framework scripts
# from. Installer 6.12.4 renders the plugin's (6.13.0-next) bmad-build
# templates; older renderers halt on their {{.name}} syntax.
BMAD_SRC = os.environ.get("KC_BMAD_SRC", "")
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
    if os.path.exists(os.path.join(dst, "scripts", "render_skill.py")):
        return  # the project's own BMAD install (a real repo) is used as it is
    if not BMAD_SRC:
        sys.exit("bmad flow: set KC_BMAD_SRC to a BMAD 6.12+ _bmad folder")
    shutil.copytree(os.path.join(BMAD_SRC, "scripts"), os.path.join(dst, "scripts"),
                    ignore=shutil.ignore_patterns("tests", "__pycache__"))
    with open(os.path.join(dst, "config.toml"), "w") as f:
        f.write(BMAD_CONFIG)


def setup_plain(repo, ktesio, spec):
    pass


def run_meta(ktesio):
    """Date and versions that name a run (docs/benchmarks/<date>-<version>-<commit>.md)."""
    def out(*c):
        try:
            return subprocess.run(c, capture_output=True, text=True).stdout.strip()
        except OSError:
            return ""
    commit = out("git", "-C", ROOT, "rev-parse", "--short=7", "HEAD") or "?"
    if out("git", "-C", ROOT, "status", "--porcelain", "--untracked-files=no"):
        commit += "-dirty"
    return {
        "date": time.strftime("%Y-%m-%d"),
        "ktesio_version": (out(ktesio, "--version").split() or ["", "?"])[-1],
        "ktesio_commit": commit,
        "claude_code": (out(REAL_CLAUDE, "--version").split() or ["?"])[0],
    }


def tooling(flow, ktesio):
    """What each flow ran with, so a result can be traced to its versions."""
    if flow == "ktesio":
        v = run_meta(ktesio)
        return f"ktesio {v['ktesio_version']} ({v['ktesio_commit']})"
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
        v = subprocess.run(["specify", "--version"], capture_output=True, text=True).stdout.strip() if shutil.which("specify") else ""
        return f"spec-kit {SPECKIT_REF or '?'} ({v or 'uvx'})"
    return "claude code"


def notes(spec):
    """Repo facts every flow gets: the same text the Ktesio flow has as records."""
    rs = spec.get("records", [])
    return "".join(f" Project rule: {r['title']}. {r['body']}" for r in rs)


FLOWS = {
    "ktesio": (setup_ktesio, lambda g, s: [f"/kb-build {g}{UNATTENDED}"]),
    "speckit": (setup_speckit, lambda g, s: [
        f"/speckit-specify {g}{notes(s)}{UNATTENDED}",
        f"/speckit-plan Python standard library only; unittest tests under tests/.{UNATTENDED}",
        f"/speckit-tasks{UNATTENDED}",
        f"/speckit-implement{UNATTENDED}",
    ]),
    "bmad": (setup_bmad, lambda g, s: [
        f"/bmad-method:bmad-spec {g}{notes(s)}{UNATTENDED}",
        f"/bmad-method:bmad-build Implement the spec you just wrote, with tests.{UNATTENDED}",
    ]),
    "plain": (setup_plain, lambda g, s: [f"{g}{notes(s)} Add tests and run them.{UNATTENDED}"]),
}


def fixture_env(spec, flow):
    """Extra environment a fixture asks for (a CARGO_TARGET_DIR, say). `{flow}`
    in a value gives each flow its own, so flows can run in parallel."""
    return {k: os.path.expanduser(v.replace("{flow}", flow)) for k, v in spec.get("env", {}).items()}


def accept(repo, fx, spec, env):
    """Score the repo with the hidden tests. Fixtures with `accept_install`
    put test files into the source tree; the flow's state is committed first
    and restored afterwards, so a chained step starts from the flow's own
    work and never sees the hidden tests."""
    install = spec.get("accept_install")
    if not install:
        shutil.copytree(os.path.join(fx, "accept"), os.path.join(repo, "accept"), dirs_exist_ok=True)
        return sh(spec["accept"].split(), repo, check=False, env=env)
    sh(["git", "add", "-A"], repo)
    sh(["git", "commit", "-qm", "bench: end of step", "--allow-empty", "--no-verify"], repo)
    for item in install:
        dst = os.path.join(repo, item["dst"])
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(os.path.join(fx, item["src"]), dst)
    for item in spec.get("accept_append", []):
        with open(os.path.join(repo, item["file"]), "a") as f:
            f.write(item["text"])
    try:
        return sh(spec["accept"].split(), repo, check=False, env=env, timeout=spec.get("accept_timeout_s", 1800))
    finally:
        sh(["git", "reset", "-q", "--hard"], repo)
        sh(["git", "clean", "-qfd"], repo)


def one(ktesio, flow, name, keep, budget, prev=None):
    """One flow on one fixture. A fixture with `chain` continues in a copy of
    the repo that flow left after the chained fixture, in a new session."""
    fx = os.path.join(BENCH, name)
    spec = json.load(open(os.path.join(fx, "fixture.json")))
    env = fixture_env(spec, flow)
    tmp = tempfile.mkdtemp(prefix=f"kc-{flow}-{name}-")
    repo = os.path.join(tmp, "repo")
    res = {"flow": flow, "name": name, "tooling": tooling(flow, ktesio), "calls": [], "error": ""}
    chained = spec.get("chain")
    if chained:
        res["chain"] = chained
        if not prev or not prev.get("dir"):
            res.update({"error": f"no kept repo from {flow}/{chained} to continue", "pass": False, "usd": 0.0,
                        "nested_usd": 0.0, "nested_calls": 0, "tokens": 0, "seconds": 0.0, "turns": 0, "models": []})
            return res
        shutil.copytree(prev["dir"], repo, symlinks=True)
    else:
        shutil.copytree(os.path.join(fx, spec.get("repo", "repo")), repo, symlinks=True)
        for a in (["init", "-q"], ["config", "user.email", "bench@example.com"], ["config", "user.name", "bench"],
                  ["add", "-A"], ["commit", "-qm", "start", "--allow-empty", "--no-verify"]):
            sh(["git", *a], repo)
    bindir, led = make_bin(tmp, ktesio, budget)
    setup, steps = FLOWS[flow]
    try:
        if not chained:
            info = setup(repo, ktesio, spec)
            if info:
                res["tooling"] = f"{res['tooling']}; {info}"
            sh(["git", "add", "-A"], repo)
            sh(["git", "commit", "-qm", f"{flow} setup", "--allow-empty", "--no-verify"], repo)
        session = None
        for prompt in steps(spec["goal"], spec):
            if left_in(led) <= 0:
                res["error"] = "budget reached"
                break
            c = claude(repo, prompt, bindir, led, session, timeout=spec.get("timeout_s", 3600), extra_env=env)
            # A resumed session's total_cost_usd is the session's running
            # total, not this call's: keep the reported figure and count only
            # the difference. (Its usage block is per call already.) A call
            # priced from its stream (it was killed) holds this call only.
            prev_usd = 0.0
            if session and c["session"] in (session, None):
                prev_usd = next((x["session_usd"] for x in reversed(res["calls"]) if x["session"] == session), 0.0)
            if c["priced_from_stream"]:
                c["session_usd"] = prev_usd + c["usd"]
            else:
                c["session_usd"] = c["usd"]
                c["usd"] = max(c["session_usd"] - prev_usd, 0.0)
            d = ledger(led)
            d["outer"] += c["usd"]
            json.dump(d, open(led, "w"))
            global_add(c["usd"])
            res["calls"].append(c)
            session = c["session"] or session
            if not c["ok"]:
                break
    except (RuntimeError, subprocess.TimeoutExpired) as e:
        res["error"] = str(e)[-1500:]
    acc_env = dict(os.environ, **env)
    try:
        acc = accept(repo, fx, spec, acc_env)
    except (RuntimeError, subprocess.TimeoutExpired) as e:
        acc = subprocess.CompletedProcess([], 1, "", f"acceptance did not run: {e}"[-1500:])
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
    ap.add_argument("--ledger", help="a budget ledger file shared by parallel runs; created with --budget-usd as its cap")
    ap.add_argument("--bench", help="fixtures folder (default: bench/); bench-real/ holds local, untracked ones")
    a = ap.parse_args()
    global BENCH, GLOBAL_LEDGER
    if a.ledger:
        GLOBAL_LEDGER = os.path.abspath(a.ledger)
        if not os.path.exists(GLOBAL_LEDGER):
            json.dump({"cap": a.budget_usd, "spent": 0.0}, open(GLOBAL_LEDGER, "w"))
    if a.bench:
        BENCH = os.path.abspath(a.bench)
    ktesio = os.path.abspath(a.ktesio)
    specs = {d: json.load(open(os.path.join(BENCH, d, "fixture.json")))
             for d in os.listdir(BENCH) if os.path.isfile(os.path.join(BENCH, d, "fixture.json"))}
    names = sorted(specs)
    if a.only:
        wanted = set(a.only.split(","))
        # A chained fixture brings the fixture it continues from.
        for n in list(wanted):
            while specs.get(n, {}).get("chain"):
                n = specs[n]["chain"]
                wanted.add(n)
        names = [n for n in names if n in wanted]
    # Chain sources run first and keep their repo for the step that continues it.
    order, seen = [], set()
    def visit(n):
        if n in seen:
            return
        seen.add(n)
        if specs[n].get("chain"):
            visit(specs[n]["chain"])
        order.append(n)
    for n in names:
        visit(n)
    sources = {specs[n]["chain"] for n in order if specs[n].get("chain")}
    meta = run_meta(ktesio)
    print(f"{meta['date']}  ktesio {meta['ktesio_version']} ({meta['ktesio_commit']})  Claude Code {meta['claude_code']}")
    results, spent, kept = [], 0.0, {}
    for name in order:
        for flow in a.flows.split(","):
            if spent >= a.budget_usd or global_left() <= 0:
                print(f"budget of ${a.budget_usd} reached; skipping {flow}/{name}")
                continue
            prev = kept.get((flow, specs[name].get("chain")))
            r = one(ktesio, flow, name, a.keep or name in sources, min(a.budget_usd - spent, global_left()), prev)
            if name in sources:
                kept[(flow, name)] = r
            spent += r["usd"]
            results.append(r)
            print(f"{name:<11} {flow:<8} {'PASS' if r['pass'] else 'FAIL'}  ${r['usd']:<8.3f} (nested ${r['nested_usd']:.3f}) {r['tokens']:>9} tok  {r['seconds']:>7} s  {','.join(r['models'])}")
            if a.out:
                json.dump({**meta, "results": results}, open(a.out, "w"), indent=1)
    print(f"total ${spent:.2f}")
    flows = sorted({r["flow"] for r in results})
    print("\nflow      pass  usd      tokens     seconds")
    for f in flows:
        rs = [r for r in results if r["flow"] == f]
        print(f"{f:<9} {sum(r['pass'] for r in rs)}/{len(rs)}   {sum(r['usd'] for r in rs):<8.3f} {sum(r['tokens'] for r in rs):<10} {sum(r['seconds'] for r in rs):.0f}")


if __name__ == "__main__":
    main()
