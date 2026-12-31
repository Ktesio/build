#!/usr/bin/env python3
"""Replay controlled workflow stalls offline. int-act5c8#ac5

Usage: python3 scripts/bench-workflow.py target/debug/ktb [--baseline /path/to/0.0.42] [--runs 3]
"""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def replay(binary, legacy):
    with tempfile.TemporaryDirectory(prefix="ktb-outcome-") as root:
        base = Path(root)
        project = base / "repo"
        control = base / "operator"
        control.mkdir()
        (project / "src").mkdir(parents=True)
        (project / ".ktesio").mkdir()
        env = dict(PATH=os.environ["PATH"], HOME=str(base), KTESIO_APPS_DIR=str(base / "apps"),
                   KTESIO_NO_UPDATE_CHECK="1", GIT_CONFIG_NOSYSTEM="1",
                   GIT_CONFIG_GLOBAL=os.devnull, GIT_AUTHOR_NAME="Replay", GIT_COMMITTER_NAME="Replay",
                   GIT_AUTHOR_EMAIL="fixture@example.org", GIT_COMMITTER_EMAIL="fixture@example.org")
        for key in ("SYSTEMROOT", "WINDIR", "LLVM_PROFILE_FILE"):
            if key in os.environ:
                env[key] = os.environ[key]

        def run(*cmd, body="", ok=True):
            result = subprocess.run(cmd, input=body, capture_output=True, text=True,
                                    cwd=project, env=(dict(env, KTESIO_CONTROL_DIR=str(control))
                                    if cmd[1] == "workflow" else env), timeout=30)
            if (result.returncode == 0) != ok or (not ok and not result.stdout):
                raise RuntimeError(f"{cmd}: {result.stderr} {result.stdout}")
            return result.stdout

        def ktb(*args, **opts):
            return json.loads(run(binary, *args, "--json", **opts))

        def git(*args):
            return run("git", "-c", "user.name=Replay", "-c", "user.email=fixture@example.org", *args)

        git("init", "-q")
        (project / ".gitignore").write_text(".ktesio/cache/\n")
        source = project / "src/check.sh"
        source.write_text("# old check\n")
        (project / "ktesio.toml").write_text(
            "[index]\nmodel='off'\n[verify]\ncommands=['sleep 0.1 && echo ran >> .git/slow',"
            "'grep clean src/check.sh', 'sleep 2']\n")
        intent = ktb("record", "intent", "--title", "Prove the exchange",
                     body="ac1: Both replies arrive.\n")["id"]
        git("add", "-A")
        git("commit", "-qm", "base")
        request = {"intent": intent, "tasks": [{"goal": "Check both replies",
                    "files": ["src/check.sh"], "check": "grep focused src/check.sh", "acs": ["ac1"]}],
                   "triage": [{"task": 0, "tier": "deep"}]}
        task = ktb("plan", body=json.dumps(request))["tasks"][0]["id"]
        now = int(time.time())
        events = [{"kind": "proof", "id": "signed-in", "stage": 1, "at": now - 5400},
                  {"kind": "attempt", "id": "window-missed", "at": now - 4200},
                  {"kind": "attempt", "id": "authorization-missing", "at": now - 3600},
                  {"kind": "prerequisite", "id": "support-1", "at": now - 1800},
                  {"kind": "prerequisite", "id": "support-2", "at": now - 600}]
        path = control / f"outcome-{intent}.json"
        data = {"condition": "exchange", "started_at": now - 6000, "events": events,
                "costs": {"model_usd_micro": 0, "infrastructure_usd_micro": 0}}
        path.write_text(json.dumps(data))
        snapshot = ktb("workflow", "inspect", task)
        triggers = []
        review_delay_s = prerequisite_limit = None
        if not legacy:
            progress = ktb("workflow", "progress", task)
            triggers = progress["reasons"]
            assert set(triggers) == {"elapsed", "misses", "prerequisites"}
            assert progress["usage"]["total_usd_micro"] == 0
            assert snapshot["progress"]["stage"] == 1
            state = progress["progress"]
            review_delay_s = state["pause_at"] - state["last_advanced_at"]
            prerequisite_limit = state["review_after"]
            assert review_delay_s <= 5400 and state["prerequisites"] == prerequisite_limit == 2
            # Verify each signal in isolation at a decision point.
            for reason, subset in [("elapsed", events[:1]), ("misses", events[1:3]),
                                   ("prerequisites", events[3:])]:
                if reason != "elapsed":
                    subset = [dict(e, at=now) for e in subset]
                path.write_text(json.dumps(dict(data, events=subset,
                                                started_at=now if reason != "elapsed" else now-6000)))
                preview = ktb("workflow", "progress", task)
                assert preview["state"] == "review" and preview["reasons"] == [reason]
            path.write_text(json.dumps(data))

        # No runner is installed. Check the grant without creating resources.
        grant = dict(id="expired", snapshot=snapshot, action="deploy", target="stage",
                     reason="offline", expires=now-1, seconds=100, tokens=1, limit=2, reserve=1,
                     deployment=dict(environment="stage", method="pipeline", effect="test",
                                     rollback="remove", approval="expired"))
        (control / "approval.json").write_text(json.dumps(grant))
        if not legacy:
            result = ktb("workflow", "readiness", task, "deploy", "stage")
            assert not result["ready"] and "current approval" in result["missing"]
        assert not (control / "pending-action").exists()

        # Independent local fixture. No workflow hold is used as run authority.
        def verify(ok=False, extra=()):
            return ktb("verify", task, "--commit", *extra, ok=ok)

        original = git("rev-parse", "HEAD")
        source.write_text("# focused, old reference\n")
        missing = verify()
        assert "ac1" in missing["failure"] and git("rev-parse", "HEAD") == original
        assert not (project / ".git/slow").exists()
        source.write_text(f"# focused {intent}#ac1\n")
        failed = verify()
        assert failed["next"] == "stop" and not failed["pass"]
        stopped = ktb("verify", task, "--status")
        assert not stopped["safe_to_retry"] and git("rev-parse", "HEAD") == original
        if not legacy:
            assert stopped["failure_kind"] == "check"
            assert len(ktb("workflow", "attempts", task)["receipts"]) == 2

        # A separate, explicitly authorized fixture repair. Time out a real
        # command, then allow one longer overall command deadline.
        source.write_text(f"# focused clean {intent}#ac1\n")
        timeout = verify(extra=("--timeout", "1"))
        assert any(c.get("timeout") for c in timeout["ran"])
        if not legacy:
            status = ktb("verify", task, "--status")
            assert status["failure_kind"] == "timeout"
        assert git("rev-parse", "HEAD") == original
        done = verify(True, ("--timeout", "10"))
        assert done["pass"] and done["sha"] == git("rev-parse", "HEAD").strip()
        assert not (control / "pending-action").exists()
        repeated = [c for c in done["ran"] if ".git/slow" in c["cmd"] and not c.get("cached")]
        assert git("rev-list", "--count", original.strip() + "..HEAD").strip() == "1"
        actions = list(control.glob("action-*.json"))
        assert not actions
        return dict(stall_reasons=triggers, citation_preflight=True, review_delay_s=review_delay_s,
                    prerequisite_limit=prerequisite_limit,
                    stopped_attempts=sum(v["next"] == "stop" for v in (missing, failed, timeout)),
                    redundant_ms=sum(c["ms"] for c in repeated),
                    reused=sum(bool(c.get("cached")) for c in done["ran"]),
                    early_commits=0, action_receipts=len(actions))


def main():
    if not __debug__:
        raise SystemExit("replay requires Python assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--runs", type=int, default=1)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    for label, path in (("baseline", args.baseline), ("candidate", args.binary)):
        if not path:
            continue
        path = path.resolve(strict=True)
        results, times = [], []
        for _ in range(args.runs):
            start = time.monotonic()
            results.append(replay(path, label == "baseline"))
            times.append(round(time.monotonic() - start, 3))
        print(json.dumps(dict(build=label, runs=results, seconds=times, median_s=statistics.median(times))))


if __name__ == "__main__":
    main()
