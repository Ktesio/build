+++
id = "dec-ceqf26"
kind = "decision"
title = "The command is ktb; on-disk names, trailers and the MCP server key keep ktesio"
created = "2026-11-27"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/Cargo.toml"]
tags = ["naming"]
+++

The command is typed rarely: hosts start it as an MCP server and skills call it, so a short name costs nothing and reads well in skill text and help. `ktb` replaces `ktesio` as the binary, in help, messages, skills, agents, the managed AGENTS.md block, docs, scripts and release archives (`ktb-<version>-<target>`).

Kept, on purpose:
- Crates and packages stay `ktesio-*`.
- On-disk names stay: `.ktesio/`, `ktesio.toml`, `KTESIO_*` env vars, the model cache folder. They name the product, and renaming them would break every existing repo for no gain.
- Commit trailers `Ktesio-Task:`, `Ktesio-Intent:` and `Ktesio-Assumption:` stay, because `digest` parses them from existing history.
- The MCP server key stays `ktesio`, so tool names (`mcp__ktesio__pack`), permission allowlists and "the ktesio `pack` tool" in skills keep working; only its `command` changes to `ktb`.

Migration: `ktb init` already rewrites an MCP entry whose command differs, so a rerun moves `.mcp.json`, `.agents/mcp.json` and `.codex/config.toml` to `ktb`. `ktb doctor` names an entry that still starts `ktesio`, and says when only the old binary is on PATH. No `ktesio` alias binary ships: it would add a second artifact to keep in step for a pre-release rename.
