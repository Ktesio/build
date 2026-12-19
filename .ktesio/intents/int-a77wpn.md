+++
id = "int-a77wpn"
kind = "intent"
title = "Keep run previews read-only and resume dependencies after a successful retry"
created = "2026-12-19"
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/tests/resume_chain.rs"]
+++

Blocked previews mutate downstream state and the blocked set survives a successful retry.
Out of scope: suppressing rebuildable index and pack cache writes.

ac1: Two previews with a stopped prerequisite preserve task, slice, attempt, outcome, spend, Git HEAD and worktree state.
ac2: A stopped A retried successfully runs dependent B then C once in that invocation, with or without preview. A repeated failure, pause or direct request for a still-blocked dependent remains blocked.
