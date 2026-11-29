+++
id = "dec-y07kd5"
kind = "decision"
title = "Untracked files older than their slice are never staged"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-stage-scope"
+++

`plan` stores the untracked files present when a slice starts (`slices.untracked`). verify stages tracked changes plus untracked files that are newer than that list or named in `files`, and flags the rest as left out. Free-text verify has no list, so with `--commit` it stops before running anything; `git add` plus `--tracked` says which files belong. Why: `git add -A` swept a person's old drafts into a build.
