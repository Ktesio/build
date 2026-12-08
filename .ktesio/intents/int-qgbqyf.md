+++
id = "int-qgbqyf"
kind = "intent"
title = "ktb init --host opencode sets OpenCode up in a repo"
created = "2026-12-07"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/src/detect.rs"]
tags = ["hosts"]
ref = "OpenCode support"
+++

OpenCode users get Ktesio Build in their sessions the same way Claude Code, Codex, Copilot CLI and ZCode users do: one `ktb init --host opencode` sets the repo up. Everything ktb writes for OpenCode lives under `.opencode/`, in OpenCode's V2 config format. Skills need no copy: OpenCode reads `.agents/skills`.

Out of scope: headless runs (separate intent), doctor rows and docs (separate intent), OpenCode's V1 config format, custom slash commands.

ac1: `ktb init --host opencode` writes `.opencode/opencode.json` with `mcp.servers.ktesio` as a local server running `ktb mcp`, and keeps every other key of an existing `.opencode/opencode.json` or `.opencode/opencode.jsonc` as it was.
ac2: It writes `.opencode/agents/ktb-fast.md`, `ktb-balanced.md`, `ktb-deep.md`, `ktb-triage.md` and `ktb-review.md` with V2 frontmatter (`description`, `mode: subagent`); an agent has no `model` line while its tier's model is `default`, and `model: <provider/model>#<effort>` when `[tiers.opencode]` sets one.
ac3: `init` writes `[tiers.opencode]` with `default` as the model of fast, balanced and deep, and leaves an existing `[tiers.opencode]` untouched.
ac4: `init` reports the skills for opencode as read from `.agents/skills` and copies none.
ac5: A second `ktb init --host opencode` reports every file unchanged.
ac6: Host detection lists opencode when `opencode` is on PATH, the config folder (`$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`) exists, or the repo holds `opencode.json`, `opencode.jsonc` or `.opencode`.
