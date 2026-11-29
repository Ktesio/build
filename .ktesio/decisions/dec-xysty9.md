+++
id = "dec-xysty9"
kind = "decision"
title = "Keep sessions on Ktesio Build with always-loaded rules that defer to an existing framework block"
created = "2026-11-29"
supersedes = ["dec-63gc2e"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-mcp/src/lib.rs", "crates/ktesio-verify/src/rules.rs"]
tags = ["migrate"]
subject = "session-rules"
+++

So agent sessions don't drift from the workflow, init keeps a managed block in AGENTS.md (CLAUDE.md imports it) and the MCP server sends the same rule as instructions; doctor reports a missing or stale block, and verify fails a task that removed it. While AGENTS.md or CLAUDE.md holds a BMAD (bmad:context) or SpecKit (SPECKIT START) block marker, the block and the instructions defer to that framework until import --cleanup removes it, and doctor shows a rules conflict. Instructions reach a host once, so they are worded to hold after the move and a tool reply says when the block went. Blocking PreToolUse hooks were left out: they only work in Claude Code and would interrupt every quick edit. Why: two opposite always-loaded rules ("only BMAD" and "never BMAD") leave agents guessing.
