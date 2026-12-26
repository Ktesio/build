+++
id = "int-29becm"
kind = "intent"
title = "Parallel worktree ktb run and parallel graph-selected ktb verify"
created = "2026-12-23"
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/run.rs", "crates/ktesio-model/src/config.rs"]
+++

Cut end-to-end multi-task build wall time by running independent slice groups in parallel isolated git worktrees and running verification lanes concurrently with index-graph-aware test selection. For teams running multi-task slices and large test suites.

Out of scope: distributed remote runners, bypassing required checks, or mutating the main checkout while a parallel worker fails.

ac1: `ktb run` executes independent tasks in the same dependency group concurrently in ephemeral isolated git worktrees when enabled (`[run] parallel` or `--parallel`), merges passing commits cleanly in deterministic order, and cleans up worktrees on success or failure without leaving partial state on the main checkout.
ac2: `[verify] parallel = true` runs independent verification commands concurrently, preserves deterministic reporting and cancellation on SIGINT/SIGTERM/MCP cancel, and keeps check caching intact.
ac3: `[verify]` commands can use `graph = true` to run whenever changed files transitively reach their covered paths via the code index graph (falling back to running all when the index is missing or stale).
