+++
id = "dec-63gc2e"
kind = "decision"
title = "Keep sessions on Ktesio Build with always-loaded rules that defer to an existing framework block"
created = "2026-11-28"
supersedes = ["dec-djba3r"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["migrate"]
subject = "session-rules"
+++

init keeps a managed block in AGENTS.md (CLAUDE.md imports it) and the MCP server sends the same rule as instructions; doctor reports a missing or stale block and competing BMAD or SpecKit skills. While AGENTS.md or CLAUDE.md holds a BMAD (bmad:context marker; prose that mentions BMAD does not count) or SpecKit (SPECKIT START) block, init writes a pending block and the MCP instructions defer to that framework until kb-migrate removes it; doctor shows a rules conflict row. Blocking PreToolUse hooks were left out: they only work in Claude Code and would interrupt every quick edit. Why: two opposite always-loaded rules ("only BMAD" and "never BMAD") leave agents guessing.
