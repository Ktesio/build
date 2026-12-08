+++
id = "int-14vtd1"
kind = "intent"
title = "ktb doctor and the docs cover OpenCode"
created = "2026-12-07"
links = ["depends_on:int-rxnxk1"]
supersedes = ["int-m30tsc"]
paths = ["crates/ktesio-hosts/src/caps.rs", "docs/content/docs/hosts.md"]
tags = ["hosts", "docs"]
+++

`ktb doctor` and the docs tell an OpenCode user what works, what is limited and how to set the tiers, so nobody has to read the code to find out.

Out of scope: testing live OpenCode features on the machine beyond the version check.

ac1: `ktb doctor` lists OpenCode's capability rows as they now are: per-task model and effort `partial` (tier agents and runs carry `provider/model#effort` once a tier sets a model; `default` means OpenCode's own model), subagents `partial` (asm-6cskx2), skills (`.agents/skills`), MCP client (`.opencode/opencode.json(c)`), headless runs (`opencode run`) and token usage `yes` (read from `step_finish` events).
ac2: `ktb doctor` marks opencode `partial` with "needs OpenCode 2 or newer" when `opencode --version` reports a major version below 2 (proved with a fake `opencode` printing `opencode v1.9.0`), and does not when it reports `opencode v2.4.5`.
ac3: docs/content/docs/hosts.md covers OpenCode in its detection, install, tier and capability tables and its own section, including how to set `[tiers.opencode]` to `provider/model` with an effort; README, docs/data/facts.toml and run.md no longer say OpenCode has no headless runs; `cd docs && zola build` and `sh docs/check.sh` pass.
