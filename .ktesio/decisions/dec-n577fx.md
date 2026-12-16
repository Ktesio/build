+++
id = "dec-n577fx"
kind = "decision"
title = "Inherited variables that name another checkout are refused, never cleared"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-6957bh"]
paths = ["crates/ktesio-model/src/checkout.rs", "crates/ktesio-verify/src/revert.rs", "crates/ktesio-index/src/sync.rs"]
tags = ["verify"]
+++

ktb finds its root on disk, while git follows `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_COMMON_DIR` and `GIT_OBJECT_DIRECTORY`. With one set, verify, sync, the check `ktb run` makes before an agent the reverts of `reject` and `plan --close`, and the vetting of a cache file (dec-1jaaz6) compare what git gives with the `.git` on disk above the root: the git dir, the top folder, the shared git dir, and that the index and the objects are inside. A mismatch is exit 3, before anything is read; another worktree of the same repo is one. With no `.git` on disk the variables say where the repo is, and the top folder must hold the root.

They are never cleared: git sets them for a hook in a linked worktree, with a `GIT_INDEX_FILE` that may be the hook's own. `git commit -a` gives that one as a full path with no `GIT_DIR`, so a hook that runs ktb in another repo would commit that repo from the first repo's index. In a linked worktree git sets `GIT_DIR` alone, and then takes the folder it runs in for the top one, so a root in a subfolder is refused with the `GIT_WORK_TREE` to set. Not chosen: setting it for git inside ktb, since each check verify runs would still see the wrong one.
