+++
id = "int-5fdy3m"
kind = "intent"
title = "A branch's slice and its review lenses are visible from every worktree"
created = "2026-12-10"
paths = ["crates/ktesio-model/src/branch.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

Issue #252: slices, their tasks and the review lenses verify chose lived only in the planning worktree's cache, so a pre-PR review from a fresh worktree of the branch could not name the slice or its lenses and had to copy them from a hand-over note.

ac1: `verify --commit` writes a `Ktesio-Review:` trailer naming the lenses of its reply, after the slice's trailers, on every task it lands, and in the message it offers for a hand commit.
ac2: `ktb status` in any checkout of the branch, a second worktree or a clone included, gives `review`: the newest slice on HEAD that none of `origin/HEAD`, `origin/main`, `origin/master`, `main` and `master` has, its intent, its tasks and every lens their trailers name; none on `main` or `master`, or when none of those refs exists.
ac3: `ktb run <slice>` in a checkout whose cache lacks the slice names the tasks HEAD has for it and their lenses instead of only "has no tasks".
