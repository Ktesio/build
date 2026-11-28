+++
id = "dec-rf6mq0"
kind = "decision"
title = "A check asking for `--allow-dirty` ends the task"
created = "2026-11-28"
paths = ["crates/ktesio-verify/src/run.rs"]
tags = ["run"]
subject = "verify-clean-tree"
+++

Verify answers `stop` when a failed check wants a clean tree (`--allow-dirty`, "working tree is dirty"). Why: verify sees the task's work before it lands.
