#!/usr/bin/env python3
"""Example operator-side runner. Install in an isolated job outside the checkout.

Only the operator can write policy.json, approval.json, the runner or its tools.
All argument vectors are operator-defined. No shell expansion or command from stdin.
"""
import json
import os
from pathlib import Path
import subprocess
import sys


def require(condition):
    if not condition:
        raise SystemExit("runner refused action")


def main():
    directory = Path(__file__).resolve().parent
    policy = json.loads((directory / "policy.json").read_text())
    root = Path(policy["root"]).resolve(strict=True)
    require(directory == Path.cwd() and not directory.is_relative_to(root))
    verb = sys.argv[1]
    request = json.load(sys.stdin)
    if verb == "execute":
        grant = json.loads((directory / "approval.json").read_text())
        require(all(request[k] == grant[k] for k in ("id", "snapshot", "action", "target")))
        require(request["snapshot"]["root"] == str(root))
        action = request["action"]
        args = policy["actions"][action][request["target"]]
        task = request["snapshot"]["task"]["id"]
        # Recheck the live project just before handing off to an isolated tool.
        ktb = policy["ktb"]
        require(Path(ktb).is_absolute())
        current = subprocess.check_output(
            [ktb, "workflow", "inspect", task, "--json"], cwd=root
        )
        require(json.loads(current) == request["snapshot"])
        if action == "verify":
            # A local project can run arbitrary hooks and checks. This example
            # is only for a trusted disposable fixture with no credentials.
            require(args == ["verify"] and policy.get("trusted_disposable_fixture") is True)
            result = subprocess.check_output(
                [ktb, "verify", task, "--commit", "--json"], cwd=root,
                env=dict(os.environ, KTESIO_ACTIVE_ACTION=request["id"])
            )
            result = json.loads(result)
            require(result["pass"] and result.get("sha"))
            print(json.dumps({k: request[k] for k in ("id", "action", "target")} |
                             {"ok": True, "evidence": result["sha"]}))
            return
    else:
        require(verb in ("tracker-read", "tracker-write"))
        require(request["destination"] == policy["destination"])
        args = policy["tracker"][verb]
    program = Path(args[0])
    require(program.is_absolute() and not program.resolve(strict=True).is_relative_to(root))
    # Adapter receives data over stdin. It must compare the remote version
    # immediately before mutation and enforce the granted resource limits.
    subprocess.run(args, input=json.dumps(request).encode(), cwd=directory, check=True)


if __name__ == "__main__":
    main()
