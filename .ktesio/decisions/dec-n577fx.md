+++
id = "dec-n577fx"
kind = "decision"
title = "Inherited variables that name another checkout are refused, never cleared"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-6957bh"]
paths = ["crates/ktesio-verify/src/gitread.rs", "crates/ktesio-verify/src/revert.rs"]
tags = ["verify"]
+++

ktb finds its root on disk, while git follows `GIT_DIR` and `GIT_WORK_TREE`. With either set, verify and the reverts of `reject` and `plan --close` compare the git dir and top folder git gives with the `.git` on disk above the root. A mismatch is exit 3, before anything is read; another worktree of the same repo is one. With no `.git` on disk the variables say where the repo is, and the top folder must hold the root.

They are never cleared: git sets them for a hook in a linked worktree, with a `GIT_INDEX_FILE` that may be the hook's own. There it sets `GIT_DIR` alone, and then takes the folder it runs in for the top one, so a root in a subfolder is refused with the `GIT_WORK_TREE` to set. Not chosen: setting it for git inside ktb, since each check verify runs would still see the wrong one.
