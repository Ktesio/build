+++
id = "dec-qegzgf"
kind = "decision"
title = "Parallel worktree ktb run and concurrent graph-selected ktb verify"
created = "2026-12-26"
links = ["implements:int-29becm"]
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/run.rs", "crates/ktesio-model/src/signal.rs"]
subject = "parallel-run-verify"
+++

Independent tasks in the same dependency group can execute concurrently in ephemeral detached git worktrees under `.ktesio/cache/worktrees/<pid>-<task>` (`ktb run --parallel` or `[run] parallel = true`). Each worker verifies inside its worktree against an isolated in-memory state store (avoiding SQLite lock contention and preventing partial state on the main checkout); after the group joins, passing commits are fast-forwarded or cherry-picked onto the main checkout in deterministic task `idx` order, conflicts abort cleanly, and RAII guards always remove and prune ephemeral worktrees.

`[verify] parallel = true` runs uncached independent verification commands concurrently under a single refcounted `signal::Trap` and multi-target `signal::RUNNING` list so SIGINT/SIGTERM/SIGHUP and MCP cancel terminate all active process groups cleanly while reporting and caching results in deterministic input order. `[verify] graph = true` (or per-lane `{ run, paths, graph = true }`) expands touched paths transitively over reverse `edges(src, dst)` in the code index, falling back conservatively to running all graph lanes whenever the index is missing, empty, stale (`meta.synced != HEAD`), or missing an added indexable file.
