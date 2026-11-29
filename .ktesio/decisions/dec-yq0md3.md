+++
id = "dec-yq0md3"
kind = "decision"
title = "A slice is open only while it has work; plan --close drops the rest"
created = "2026-11-29"
links = ["implements:int-mhzq7e"]
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["guard"]
subject = "slice-lifecycle"
+++

A slice's status follows its tasks: verify marks it `done` with its last task, any re-plan sets it again (`open` when work is left, whatever ended it), and `plan {slice, close: true}` deletes the unfinished tasks and marks it `closed`. Close lives in `plan` because plan owns slices and a tenth MCP tool costs schema tokens. Rows an older re-plan left at a task's own position (same slice, idx and goal) are copies, never a current plan's tasks: `status` skips them in its read-only query and `Store::open` deletes them once (meta `tidy_slices`), keeping the done one, else the one tried most. Why: `status` sent people to `ktb run` for slices whose work was done, and nothing could end one.
