+++
id = "dec-c7hxq1"
kind = "decision"
title = "One commit per verified task, with Ktesio trailers"
created = "2026-11-26"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-commit"
+++

verify commits only on a pass, with Ktesio-Task, Ktesio-Slice, Ktesio-Intent and one Ktesio-Assumption per assumption it built on, plus the tracker ref. Conventional-commit prefixes only when the repo's history uses them. Passing commands are cached by a hash of HEAD, the diff and changed files. Failure path: retry at the same tier, then escalate one tier, then stop only this branch. Why: trailers make rollback lists exact (git log --grep) with no extra state.
