+++
id = "dec-y07kd5"
kind = "decision"
title = "verify stages a slice's own changes; records alone need no checks"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-stage-scope"
+++

`plan` stores the untracked files present when a slice starts (`slices.untracked`). verify stages tracked changes plus untracked files newer than that list or named in `files`, and flags the rest. Free-text verify has no list: with `--commit` it stops until `git add` plus `--tracked` say which belong. When every changed path is under `.ktesio/`, no repo command starts; given a finished id they go in as a follow-up. Why: `git add -A` swept a person's old drafts into history, and records written once a slice ended had no route in.
