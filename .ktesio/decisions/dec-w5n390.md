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

verify writes `Ktesio-Review: <lenses>` beside `Ktesio-Slice:` and `Ktesio-Task:` on each task it lands. `ktb status` reads those lines in the last paragraph of each message HEAD has that none of `origin/HEAD`, `origin/main`, `origin/master`, `main` and `master` has (one `git log` with `--not --glob`, skipped on `main` or `master`), not through git's trailer parser, which a `Refs ABC-12` line turns off, and gives `review`: the newest slice, its intent, its tasks and every lens in verify's order. It runs beside progress, only in a repo with intents; that third `git` process off `main` is why int-s3y4vp restates int-mjp867's ac5. `ktb run <slice>` names the same when this checkout's cache lacks the slice. The branch carries it to every worktree and clone; nothing new on disk, and per-worktree run state stays as dec-c01ssz says.
Not chosen: the cache in the shared git dir (sibling worktrees would see and resume each other's slices), reading other worktrees' caches (the planning one is often removed), a slice file in the tree (churn in every PR).
Why: a pre-PR review in a fresh worktree had to guess the lens set (#252).
