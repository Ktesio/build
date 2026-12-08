+++
id = "int-m30tsc"
kind = "intent"
title = "ktb doctor and the docs cover OpenCode"
created = "2026-12-07"
links = ["depends_on:int-qgbqyf"]
paths = ["crates/ktesio-hosts/src/caps.rs", "docs/content/docs/hosts.md"]
tags = ["hosts", "docs"]
+++

`ktb doctor` and the docs tell an OpenCode user what works, what is limited and how to set the tiers, so nobody has to read the code to find out.

Out of scope: testing live OpenCode features on the machine beyond the version check.

ac1: `ktb doctor` lists OpenCode's capability rows: per-task model and effort `partial` (tier agents carry `provider/model#effort` once set; `default` means the host's model), subagents, skills (`.agents/skills`), MCP client (`.opencode/opencode.json`), headless runs (`opencode run`) and token usage `partial` (estimated).
ac2: `ktb doctor` marks opencode `partial` with "needs OpenCode 2 or newer" when `opencode --version` reports a major version below 2.
ac3: docs/content/docs/hosts.md covers OpenCode in its detection, install, tier and capability tables, including how to set `[tiers.opencode]` to `provider/model#effort`; `cd docs && zola build` and `sh docs/check.sh` pass.
