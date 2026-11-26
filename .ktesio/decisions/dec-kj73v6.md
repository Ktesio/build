+++
id = "dec-kj73v6"
kind = "decision"
title = "Nine MCP tools; accept and reject are digest arguments"
created = "2026-11-26"
paths = ["crates/ktesio-mcp/src/lib.rs"]
tags = ["mcp"]
subject = "tool-surface"
+++

status, recall, record, sync, pack, plan, verify, check, digest. Settling an assumption is digest {accept|reject, note, revert}, and the CLI twins accept/reject call the same function. Recall walks links with from/edge/depth instead of a separate graph tool. Why: tool schemas sit in every host session's context; all nine stay under 1,500 tokens.
