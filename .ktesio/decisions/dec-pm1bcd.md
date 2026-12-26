+++
id = "dec-pm1bcd"
kind = "decision"
title = "Pure-Rust .git metadata and binary index reader for hot paths"
created = "2026-12-25"
links = ["implements:int-dt2t6z"]
paths = ["crates/ktesio-model/src/git.rs", "crates/ktesio-model/src/scan.rs", "crates/ktesio-cli/tests/spawns.rs"]
subject = "native-git-reader"
+++

Hot ktb commands resolve `.git` directories, common worktree directories, `HEAD` (symbolic refs, loose refs, `packed-refs`, detached SHA-1/SHA-256), branch names, and binary `.git/index` (v2/v3/v4) tracked lists and working-tree changes in pure Rust without adding external git crates (`gix`/`git2`) to stay strictly under the 28 MB binary ceiling.

Any `GIT_*` environment override, reftable storage, sparse/split/SHA-256 index, submodule, `.gitattributes`, or non-standard ignore rule falls back transparently to spawning `git`, preserving all safety and fault-diagnostic invariants in `faults.rs` and `git_env.rs`.
