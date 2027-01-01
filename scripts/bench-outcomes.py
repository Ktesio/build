#!/usr/bin/env python3
"""Measure a fragmented outcome with fresh Git worktrees and real commands.

The candidate must stop before an unreviewed launch. The optional v0.0.43
comparison runs the same workload without commands unavailable in that version.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time


def require(condition, evidence):
    if not condition:
        raise RuntimeError(evidence)


# The state being tested lives outside Git. Only the diagnostic creates the
# reply. The launch log is independent of the status and receipt under test.
EXCHANGE = r"""
from pathlib import Path
import sys

home = Path.home()
request, reply = home / "request", home / "reply"
step = sys.argv[1]
if step == "send":
    request.write_text("hello")
    assert request.read_text() == "hello"
elif step == "read":
    assert reply.read_text() == "reply to hello"
else:
    with (home / "launches").open("a") as log:
        print(step, file=log)
    if step.startswith("miss"):
        if not reply.exists():
            raise SystemExit("reply missing")
    elif step == "diagnostic":
        reply.write_text("reply to " + request.read_text())
    elif not Path(step + ".txt").is_file():
        raise SystemExit("support file missing")
"""

CLEANUP = r"""
import json, sys
from pathlib import Path
r = json.load(sys.stdin)
Path("reserved").unlink()
print(json.dumps({k: r[k] for k in ("id", "action", "target")} |
                 {"ok": True, "evidence": "reservation released"}))
"""


def replay(binary, legacy=False):
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="ktb-outcome-") as raw:
        base = Path(raw).resolve()
        main, home, operator = (base / name for name in ("main", "home", "operator"))
        for directory in (main, home, operator):
            directory.mkdir()
        (main / ".ktesio").mkdir()
        env = dict(PATH=os.environ["PATH"], HOME=str(home), KTESIO_APPS_DIR=str(home / "apps"),
                   KTESIO_NO_UPDATE_CHECK="1", KTESIO_NO_PRICE_FETCH="1",
                   GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        if "LLVM_PROFILE_FILE" in os.environ:
            env["LLVM_PROFILE_FILE"] = os.environ["LLVM_PROFILE_FILE"]

        def run(root, *args, data="", ok=True, managed=False):
            child = dict(env, KTESIO_CONTROL_DIR=str(operator)) if managed else env
            result = subprocess.run(args, cwd=root, env=child, input=data, text=True,
                                    capture_output=True, timeout=40)
            require((result.returncode == 0) == ok, (args, result.stderr, result.stdout))
            return result.stdout if ok else result.stdout + result.stderr

        def kt(root, *args, **kw):
            return json.loads(run(root, binary, *args, "--json", **kw))

        def git(root, *args):
            return run(root, "git", *args).strip()

        def task(root, name):
            intent = kt(root, "record", "intent", "--title", f"Check {name}",
                        data=f"Confirm the {name} step.")
            plan = {"intent": intent["id"], "tasks": [{
                "goal": f"Check {name}", "files": [name + ".txt"],
                "check": "python3 exchange.py " + name}]}
            row = kt(root, "plan", data=json.dumps(plan))["tasks"][0]
            require(not row.get("needs_triage"), row)
            return intent["id"], row["id"]

        def child(name, controlled=False):
            root = base / name
            git(main, "worktree", "add", "-qb", "work-" + name, str(root), "HEAD")
            if controlled:
                kt(root, "tracker", "choose", "none")
                git(root, "add", ".ktesio/work-items.json")
                git(root, "commit", "-qm", "Configure the disposable operator")
            intent, item = task(root, name)
            require(intent not in intents and item not in tasks, (intent, item))
            intents.add(intent)
            tasks.add(item)
            (root / (name + ".txt")).write_text(name + "\n")
            return root, item

        def report(root, item):
            return kt(root, "workflow", "progress", item)

        def observe(root, item, kind, ref, *extra):
            if not legacy:
                kt(root, "workflow", "observe", item, kind, ref, *extra)

        def receipt(root, item):
            return kt(root, "verify", item, "--status")

        def launches():
            return (home / "launches").read_text().splitlines()

        def hold(root, item):
            before = receipt(root, item), launches()
            message = run(root, binary, "verify", item, "--json", ok=False)
            require("stalled" in message, message)
            require((receipt(root, item), launches()) == before, "held check was launched")

        def execute(root, item, action):
            snapshot = kt(root, "workflow", "inspect", item, managed=True)
            grant = dict(id="fixture-" + action, snapshot=snapshot, action=action,
                         target="local", reason="disposable fixture", expires=int(time.time()) + 90,
                         seconds=30, tokens=100, limit=1000, reserve=200)
            if action == "rollback":
                grant["deployment"] = dict(environment="local", method="pipeline",
                                           approval="fixture", effect="release", rollback="cleanup")
            (operator / "approval.json").write_text(json.dumps(grant))
            return kt(root, "workflow", "execute", item, action, "local", managed=True)

        # int-j3nsxh#ac1. No progress files or edited clocks. Start with a
        # real local milestone, then change task, intent, checkout and process.
        git(main, "init", "-q")
        git(main, "config", "user.name", "Replay")
        git(main, "config", "user.email", "replay@example.org")
        (main / ".gitignore").write_text(".ktesio/cache/\n")
        (main / "ktesio.toml").write_text("[index]\nmodel='off'\n[verify]\ndetect=false\n")
        (main / "exchange.py").write_text(EXCHANGE)
        git(main, "add", ".")
        git(main, "commit", "-qm", "Start fixture")
        parent, first = task(main, "exchange")
        intents, tasks = {parent}, {first}
        git(main, "add", ".ktesio")
        git(main, "commit", "-qm", "Track the original exchange")
        initial = report(main, first)["state"]
        if not legacy:
            require(initial == "unmeasured", initial)
            require(kt(main, "workflow", "focus")["outcome"] is None, "unexpected focus")
            kt(main, "workflow", "focus", parent)
        run(main, sys.executable, "exchange.py", "send")
        observe(main, first, "proof", "request-visible", "1")
        original = report(main, first)["progress"]
        if not legacy:
            require(original["pause_at"] - original["last_advanced_at"] == 5400, original)
        misses = []
        for name in ("miss-one", "miss-two"):
            root, item = child(name)
            run(root, binary, "verify", item, "--commit", "--json", ok=False)
            failed = receipt(root, item)
            require(failed.get("failure_kind") == "check", failed)
            p = report(root, item)
            misses.append(p["progress"]["misses"])
            if not legacy:
                require(p["progress"]["parent"] == parent, p)
                require(p["progress"]["pause_at"] == original["pause_at"], p)
                require(p["progress"]["shared"]["last_event"]["id"] == failed["id"], p)
        require(launches() == ["miss-one", "miss-two"], launches())

        # int-j3nsxh#ac2. Resume in a fresh checkout after a real pause.
        time.sleep(1.05)
        root, item = child("diagnostic")
        resumed = report(root, item)
        require(receipt(root, item)["state"] == "missing", resumed)
        diagnostic = root, item
        before = len(launches())
        if legacy:
            kt(root, "verify", item)
        else:
            require(misses == [1, 2] and resumed["state"] == "review"
                    and resumed["reasons"] == ["misses"], resumed)
            require(resumed["idle_s"] >= 1 and resumed["progress"]["proof"] == "request-visible",
                    resumed)
            hold(root, item)
        unreviewed = len(launches()) - before
        if not legacy:
            review = dict(diagnostic="replay a single reply", investment="replace transport",
                          defer="wait for operator", estimated_seconds=10,
                          cost="offline fixture", decision="diagnostic")
            kt(root, "workflow", "review", item, "verify", "owner-replay", data=json.dumps(review))
            kt(root, "verify", item)
        require(launches().count("diagnostic") == 1, launches())
        if not legacy:
            hold(root, item)
        run(root, sys.executable, "exchange.py", "read")
        observe(root, item, "proof", "reply-visible", "2")
        advanced = report(root, item)
        if not legacy:
            require(advanced["state"] == "tracking" and advanced["progress"]["stage"] == 2
                    and advanced["progress"]["misses"] == 0, advanced)

        # Two supporting commits with real Git merges. Execute the second
        # under an operator grant so cleanup uses the normal control path.
        counts = []
        for name in ("client", "server"):
            controlled = name == "server"
            root, item = child(name, controlled)
            if controlled:
                runner = operator / "runner"
                shutil.copyfile(Path(__file__).with_name("controlled-runner.py"), runner)
                runner.chmod(0o700)
                policy = dict(root=str(root), ktb=str(binary), trusted_disposable_fixture=True,
                              actions={"verify": {"local": ["verify"]},
                                       "rollback": {"local": [sys.executable, "-c", CLEANUP]}})
                (operator / "policy.json").write_text(json.dumps(policy))
                (operator / "reserved").touch()
                execute(root, item, "verify")
            else:
                kt(root, "verify", item, "--commit")
            done = receipt(root, item)
            require(done["pass"] and done["sha"] == git(root, "rev-parse", "HEAD"), done)
            git(main, "merge", "--no-ff", "-qm", "Merge " + name, done["sha"])
            merge = git(main, "rev-parse", "HEAD")
            require(git(main, "rev-parse", "HEAD^2") == done["sha"], merge)
            observe(root, item, "merge", merge)
            status = report(root, item)
            counts.append(status["progress"]["prerequisites"])
            if not controlled:
                git(main, "worktree", "remove", str(root))
        if not legacy:
            require(counts == [1, 2] and status["state"] == "review"
                    and status["reasons"] == ["prerequisites"], status)
            require(status["progress"]["proof"] == "reply-visible", status)
            hold(*diagnostic)
        execute(root, item, "rollback")
        require(not (operator / "reserved").exists(), "cleanup blocked")
        if not legacy:
            require(report(main, first)["state"] == "review", "cleanup cleared the hold")
            require(len(tasks) == 6 and launches() == ["miss-one", "miss-two", "diagnostic",
                                                       "client", "server"], launches())
        return dict(initial=initial, linked_checkouts=len(tasks) - 1, misses=misses,
                    unreviewed_launches_after_misses=unreviewed,
                    on_resume=resumed["state"], resume_idle_s=resumed["idle_s"],
                    prerequisites=counts, after_merges=status["state"],
                    launches=launches(), cleanup=True, elapsed_s=round(time.monotonic() - started, 3))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--baseline", type=Path, help="path to v0.0.43")
    parser.add_argument("--runs", type=int, default=1)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    for label, path in (("baseline", args.baseline), ("candidate", args.binary)):
        if path is None:
            continue
        binary = path.resolve(strict=True)
        results = [replay(binary, label == "baseline") for _ in range(args.runs)]
        print(json.dumps({"build": label, "runs": results,
                          "median_s": statistics.median(r["elapsed_s"] for r in results)}))


if __name__ == "__main__":
    main()
