+++
id = "int-c0kkth"
kind = "intent"
title = "Safe config and state writes in init, import and update"
created = "2026-12-12"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-model/src/moves.rs", "crates/ktesio-cli/src/update.rs"]
tags = ["init", "resilience"]
+++

`ktb init`, `ktb import` and `ktb update` touch files the person owns (rules, MCP configs, ktesio.toml) and state ktb keeps (the moves mark). A failed or odd write must never lose what was there, and an error must say which file it is about. For anyone whose AGENTS.md, CLAUDE.md or MCP config ktb could silently replace, and for anyone told a good brew upgrade failed.

Out of scope: record files under `.ktesio/` other than the moves mark, the cache database, and the lock model (lane E).

ac1: `ktb init` (plan and apply, dry run included) stops with exit 3 and names the file when AGENTS.md, CLAUDE.md, `.mcp.json`, `.agents/mcp.json` or `.codex/config.toml` exists but cannot be read (for example AGENTS.md holding `# R\x92`); the file's bytes are unchanged, and `ktb doctor` reports it unreadable instead of advising `ktb init`. Only a missing file counts as empty.
ac2: init and import write config and rules files atomically: when the final rename fails, the original file is intact, no temp file is left, the file's permissions are kept, and the error names the path.
ac3: the moves mark is saved atomically; when its folder is read-only the old sha is kept and a warning is shown, instead of a truncated mark read as a first run.
ac4: `ktb update` accepts a brew upgrade whose `brew list --versions ktb` still lists older versions next to the latest (`ktb 0.0.33 0.0.34`), with no false exit 3.
