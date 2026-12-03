+++
id = "dec-vxkdat"
kind = "decision"
title = "MCP requests follow the client's first root, asked each time"
created = "2026-12-03"
links = ["implements:int-rs4tbk", "depends_on:dec-06c2yb"]
paths = ["crates/ktesio-mcp/src/lib.rs"]
tags = ["mcp"]
subject = "mcp-root"
+++

`ktb mcp` found its repo once, from the folder the host started it in. Claude Code starts a project's MCP entries in the main checkout (`--project-config-root`, `CLAUDE_PROJECT_DIR`) even for a session in one of its worktrees, so every request wrote there.

Now, when the client says at `initialize` that it offers roots, each `tools/call` first sends `roots/list` and acts on the first root that lies in a checkout; the repo and store are found again when that changes. Claude Code 2.1.334 answers with the session's folder first, then its added folders, and moves that folder on EnterWorktree without a `list_changed` notification, so asking every time is the only answer that stays right; it costs one stdio round trip. A first root in a git checkout with no `ktesio.toml` fails there, as `ktb` run in it would (dec-6957bh), rather than falling back to another checkout.

Stdin moves to one reader thread so the wait has a 3 s timeout. A client that never answers is asked once, then the start folder is used and replies say so; one that has answered keeps being asked, and a miss keeps its last answer, since the start folder is the one known to be wrong. No async runtime or pool (dec-06c2yb). The framework-block rules sent at `initialize` still come from the start folder. A root is trusted as `ktb` run there would be: its `[verify]` commands run.

Not chosen: a `cwd` argument everywhere (schema budget, and the agent would have to pass it), the process environment (fixed at spawn and names the main checkout), or refusing writes when the folders differ (roots say which folder is right).
