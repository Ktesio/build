+++
id = "dec-w5n390"
kind = "decision"
title = "Review lenses travel as trailers; status names the branch's slice"
created = "2026-12-10"
links = ["implements:int-5fdy3m"]
paths = ["crates/ktesio-model/src/branch.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "branch-review"
+++

verify writes `Ktesio-Review: <lenses>` beside `Ktesio-Slice:` and `Ktesio-Task:` on each task it lands. `ktb status` reads those trailers on HEAD past the default branch (`origin/HEAD`, else `main`, else `master`) and gives `review`: the newest slice, its intent, its tasks and every lens in verify's order. It runs beside progress, only in a repo with intents. `ktb run <slice>` names the same when this checkout's cache lacks the slice. The branch carries it to every worktree and clone; nothing new on disk, and per-worktree run state stays as dec-c01ssz says.
Not chosen: the cache in the shared git dir (sibling worktrees would see and resume each other's slices), reading other worktrees' caches (the planning one is often removed), a slice file in the tree (churn in every PR).
Why: a pre-PR review in a fresh worktree had to guess the lens set (#252).
