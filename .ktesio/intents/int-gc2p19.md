+++
id = "int-gc2p19"
kind = "intent"
title = "Index, store, context and verify scale cleanly to large repos"
created = "2026-12-17"
paths = ["crates/ktesio-index/src/extract.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-model/src/checkout.rs", "crates/ktesio-model/src/scan.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-verify/src/check.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["perf", "index", "storage", "context", "verify"]
+++

At tens of thousands of source files, binary files with code extensions stall parsing, new worktrees pay a full first sync, one-file edits redo whole-repo edge and vector sweeps, vector search pays random join lookups, check/digest pay a duplicate stat pass, and first sync holds every parsed file in memory at once. Keep indexing, seeding, search and checks fast, bounded and deterministic at scale.

Out of scope: record-file caching, supersede-impact git-log bounding, fsmonitor integration, and schema changes that break existing caches without a migration.

- ac1: a file whose first 8 KiB hold a NUL byte is indexed as `lang = "binary"` with 0 symbols and no tree-sitter parse regardless of extension, and tree-sitter parsing is bounded by a deterministic progress-callback work counter (not wall clock) so pathological inputs cancel identically every run while normal code parses identically.
- ac2: when a worktree has no `.ktesio/cache/index.db`, opening the store seeds it via SQLite `VACUUM INTO` from a vetted, same-schema sibling worktree cache (atomically renamed and vetted, with all sibling run-state tables cleared so no slices, tasks, outcomes, spend or goal runs leak) plus its blob-keyed scan cache if present; normal sync then re-checks the seeded index and skips re-parsing unchanged files.
- ac3: module edges stay a full pass below 50,000 files and switch to incremental updates (recomputing only affected links) at 50,000 files and above; randomized edits, additions, deletions and AMBIGUOUS-threshold crossings on the incremental path match `sync --full`.
- ac4: orphan vector GC runs every sync below 50,000 files and is amortized from 50,000 files up (plus on `--full` or model change) so a one-file edit above the threshold sweeps 0 rows while shared vectors survive and orphans are collected once the threshold passes; `embed_pending` uses per-item `emb` lookups when `todo` is small instead of loading every hash.
- ac5: vector search scores unique vectors in one sequential pass over `emb` with deterministic score and ascending-id tie order matching the join scan, and `vectors_scored_per_search` caps match the new counts.
- ac6: `check` and `digest` avoid a redundant full `lstat` pass on top of sync by reusing git's clean working-tree state while still catching every edit, deletion, racy mtime, untracked file and working outside git.
- ac7: a first or large sync parses and inserts files in bounded chunks inside the same SQLite transaction so peak memory stays bounded, producing rows identical to an unchunked sync and rolling back atomically on error.
