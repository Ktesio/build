+++
id = "dec-fe277s"
kind = "decision"
title = "Recover verification before dispatching another attempt"
created = "2026-12-26"
links = ["implements:int-7pqvf3"]
paths = ["crates/ktesio-verify/src/attempt.rs"]
subject = "verification-recovery"
+++

Keep a per-task verification lock and atomic receipt shared by CLI and MCP. A lost reply can be inspected without repeating Git operations. A killed process leaves an unknown outcome. Reap any surviving processes and require acknowledgement after inspection before another worker starts.
