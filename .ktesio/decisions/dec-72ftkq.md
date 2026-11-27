+++
id = "dec-72ftkq"
kind = "decision"
title = "ktesio run puts the context pack in the prompt and drives host CLIs headless"
created = "2026-11-26"
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["routing"]
subject = "headless-run"
+++

The pack is computed in Rust and sent in the prompt, so the host needs no MCP round trip (Claude runs with --strict-mcp-config). Claude: claude -p --output-format json --model --effort --permission-mode acceptEdits --permission-prompts none --allowedTools "Read Edit Write Glob Grep Bash" --no-session-persistence; usage and total_cost_usd come from the result object, the model from modelUsage. Codex: codex exec --json --sandbox workspace-write, effort via -c model_reasoning_effort or --profile kb-<tier>, prompt on stdin with "-"; usage summed from turn.completed, no cost reported. Other hosts: [run] cmd with KTESIO_TIER/MODEL/EFFORT/TASK env. Tasks run one at a time in M3 because verify commits from one working tree; parallel groups need worktrees.
