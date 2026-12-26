#!/usr/bin/env python3
"""Replay the installed editor contracts and CLI/MCP handoff without live hosts."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


HOSTS = {
    "claude": ".mcp.json",
    "codex": ".codex/config.toml",
    "copilot": ".mcp.json",
    "zcode": ".agents/mcp.json",
    "opencode": ".opencode/opencode.json",
    "cursor": ".cursor/mcp.json",
    "gemini": ".gemini/settings.json",
    "antigravity": "../home/.gemini/antigravity/mcp_config.json",
    "windsurf": "../home/.codeium/windsurf/mcp_config.json",
    "cline": ".roo/mcp.json",
    "aider": ".aider.conf.yml",
}

JOURNEYS = (
    ("New product", "Build first flow with missing input", "flow.py"),
    ("Existing product", "Preserve existing behavior", "existing.py"),
    ("Pivot", "Retire the earlier requirement", "scope.md"),
    ("profile", "Measure latency within resource limits", "measure.py"),
    ("copy alone", "Review the error message in context", "copy.md"),
)


def exercise(ktb, host, entry, folder):
    repo, home = folder / "project", folder / "home"
    repo.mkdir()
    home.mkdir()
    env = dict(HOME=str(home), PATH=os.environ["PATH"], KTESIO_NO_UPDATE_CHECK="1",
               KTESIO_APPS_DIR=str(home / "apps"), GIT_CONFIG_NOSYSTEM="1")

    def run(*args, data="", ok=True):
        result = subprocess.run(args, cwd=repo, env=env, input=data, text=True,
                                capture_output=True, timeout=30)
        if (result.returncode == 0) != ok:
            raise RuntimeError((host, args, result.stdout, result.stderr))
        return result.stdout if ok else result.stderr

    def rpc(name, data, error=False):
        request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": name, "arguments": data}}
        reply = json.loads(run(ktb, "mcp", data=json.dumps(request) + "\n"))["result"]
        assert bool(reply.get("isError")) == error, (host, name, reply)
        text = reply["content"][0]["text"]
        return text if error else json.loads(text)

    run("git", "init", "-q")
    (repo / "ktesio.toml").write_text('[index]\nmodel = "off"\n')
    run(ktb, "init", "--host", host, "--yes")
    existing = repo / "existing.py"
    existing.write_text("# local edit\n")
    run(ktb, "init", "--host", host, "--yes")
    assert existing.read_text() == "# local edit\n"
    assert ("AGENTS.md" if host == "aider" else "ktesio") in (repo / entry).read_text()
    guide = (repo / ".agents/skills/ktb-workflow/SKILL.md").read_text()
    run(ktb, "tracker", "choose", "none")
    # Also prove the boundary when there are no unresolved questions.
    ready = {"tasks": [{"goal": "Check the local edit", "files": ["existing.py"],
                        "check": "git status --short"}]}
    ready_id = json.loads(run(ktb, "plan", "--json", data=json.dumps(ready)))["tasks"][0]["id"]
    denied = "verification needs a controlled runner"
    assert denied in run(ktb, "verify", ready_id, "--commit", ok=False)
    if host != "aider":
        assert denied in rpc("verify", {"task": ready_id, "commit": True}, error=True)
    for marker, goal, path in JOURNEYS:
        assert marker.lower() in guide.lower(), (host, marker)
        plan = {"tasks": [{"goal": goal, "files": [path], "check": "git status --short"}],
                "calls": [{"text": goal + "?", "context": marker, "direction": True,
                           "recommend": "Keep approved scope", "why_now": "Blocks the next edit"}]}
        result = json.loads(run(ktb, "plan", "--json", data=json.dumps(plan)))
        task = result["tasks"][0]["id"]
        assert marker in result["card"]
        if host != "aider":
            recovered = rpc("plan", {"slice": result["slice"]})
            assert denied in rpc("verify", {"task": task, "commit": True}, error=True)
        else:
            recovered = json.loads(run(ktb, "plan", "--json",
                                       data=json.dumps({"slice": result["slice"]})))
        assert recovered["card"] == result["card"]
        assert "planning and review only" in run(ktb, "run", task, ok=False)
        assert denied in run(ktb, "verify", task, "--commit", ok=False)
        assert not (repo / path).exists() or path == "existing.py"
    status = json.loads(run(ktb, "status", "--json"))
    assert status["work_items"]["provider"] == "none"
    assert status["open"]["questions"] == len(JOURNEYS), (host, status["open"])
    assert existing.read_text() == "# local edit\n"
    print(f"{host}: {len(JOURNEYS)} recovered journeys, no unauthorized writes")


if __name__ == "__main__":
    for key, config in HOSTS.items():
        with tempfile.TemporaryDirectory() as work:
            exercise(str(Path(sys.argv[1]).resolve()), key, config, Path(work))
