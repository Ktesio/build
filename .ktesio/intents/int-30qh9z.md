+++
id = "int-30qh9z"
kind = "intent"
title = "First-class host support for Cursor, Gemini CLI, Antigravity, Windsurf, Cline/Roo Code, and Aider"
created = "2026-12-23"
paths = ["crates/ktesio-hosts/src", "crates/ktesio-cli/src/init.rs", "crates/ktesio-cli/src/doctor.rs", "docs/content/docs/hosts.md"]
+++

Let teams adopt Ktesio Build on every major AI coding host with one consistent `ktb init`, `ktb doctor`, and `ktb run` experience. For developers using Cursor, Gemini CLI, Antigravity, Windsurf, Cline/Roo Code, and Aider alongside existing hosts.

Out of scope: modifying global user configs without `--yes` approval, or exceeding the skill/agent/schema token budgets.

ac1: `ktb init --host <name>` detects and installs rules, skills/agents, and MCP entries cleanly (preserving existing user settings and gating user-level files behind `--yes`) for cursor, gemini, antigravity, windsurf, cline, and aider.
ac2: `ktb doctor` reports accurate capability rows, readiness, and fallbacks for all six new hosts without spawning unnecessary processes.
ac3: `ktb run` supports headless execution for hosts with a headless CLI (gemini, aider, and custom runner fallback where headless CLI is absent), with offline tests and updated docs/content/docs/hosts.md.
