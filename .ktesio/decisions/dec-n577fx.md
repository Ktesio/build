+++
id = "dec-n577fx"
kind = "decision"
title = "An inherited GIT_DIR of another checkout is refused, never cleared"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-6957bh"]
paths = ["crates/ktesio-verify/src/gitread.rs", "crates/ktesio-verify/src/revert.rs"]
tags = ["verify"]
+++

ktb finds its root on disk, while git follows `GIT_DIR` and `GIT_WORK_TREE`: set for another repo, verify read that repo's changes and committed there. With either set, verify and the reverts of `reject` and `plan --close` ask git once for its git dir and work tree and compare them with the `.git` on disk above the root; a mismatch is exit 3, before anything is read. With no `.git` on disk the variables say where the repo is, and their work tree must hold the root.

The git dir is compared, not only the common dir: another worktree of the same repo shares the common dir, and the commit would land on its branch. They are never cleared, because git sets them for hooks, in linked worktrees too, with a `GIT_INDEX_FILE` that may be the commit's own. With neither set nothing more is run.
