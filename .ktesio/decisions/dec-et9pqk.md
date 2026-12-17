+++
id = "dec-et9pqk"
kind = "decision"
title = "Seed a new worktree cache from a vetted sibling, re-checked by sync"
created = "2026-12-17"
links = ["implements:int-gc2p19", "depends_on:dec-1jaaz6"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-model/src/checkout.rs", "crates/ktesio-model/src/scan.rs"]
tags = ["storage", "perf"]
subject = "worktree-seed"
+++

When a checkout opens `.ktesio/cache/index.db` for the first time (missing under `vet.lock`), it discovers sibling worktrees from `.git` metadata without spawning git and seeds from the most recently active vetted, same-schema sibling via SQLite `VACUUM INTO` into a temp file, clearing all checkout-local run-state tables (`slices`, `tasks`, `outcomes`, `goal_runs`, `spend`, `asm_uses`, `verify_cache`, `triage`, `triaged`, `team`, `packs`) and checkout-local `meta` keys (`synced`, `gen`, `rec_print`, `digest_at`, `member`, `ktb`) before atomically renaming and vetting the new file. It also copies a sibling's blob-keyed `.ktesio/cache/scan` if absent, and `scan` does the same on a first `status`.

Why: a new worktree otherwise pays a full tree-sitter parse and a full `git grep`. After the one-time seed, each worktree owns an independent cache and normal `sync` re-checks every file and record against this worktree's tree, reusing cached hashes, symbols and vectors for unchanged content while carrying zero sibling run state.
