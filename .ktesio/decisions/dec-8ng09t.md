+++
id = "dec-8ng09t"
kind = "decision"
title = "Slice revert and reject revert share one helper"
created = "2026-12-11"
links = ["depends_on:dec-4sx8xk", "depends_on:dec-tpcrq0"]
paths = ["crates/ktesio-verify/src/digest.rs", "crates/ktesio-verify/src/revert.rs"]
tags = ["git", "unattended"]
subject = "revert-helper"
+++

Closing a slice with `--revert` and `reject --revert` share one helper in ktesio-verify (`revert.rs`). It refuses a dirty tracked tree, an operation in progress (revert, cherry-pick, merge, rebase, sequencer) and a revert that would overwrite an ignored local file; then it runs `git revert --no-commit` over the named commits, newest first, restores `.ktesio/` to exactly HEAD in index and tree (`git restore --source=HEAD --staged --worktree`, so a record a reverted commit deleted stays deleted), stages only the paths its caller names (none for a slice; the new "Rejected:" decision for `reject`), never untracked `.ktesio/` files, and makes one commit carrying `Ktesio-Reverted:`. On any failure it runs `git revert --abort`, unstages the caller's paths so a new record stays on disk, and resets tracked files to the HEAD it recorded first (`--merge`, keeping edits made meanwhile).

Why: two copies of the same git sequence drift (dec-4sx8xk keeps records through a revert; both paths must), and each failure path must leave the person's work as it was.

Not chosen: a second copy in ktesio-guard; `git add -- .ktesio` (it swept untracked records in); `reset --hard` on failure (it deleted a staged new record and edits made during a hook). Taken unattended: the recommended option of the plan card.
