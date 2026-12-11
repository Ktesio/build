+++
id = "int-4scabw"
kind = "intent"
title = "verify takes the branch's tasks in a worktree that did not plan them"
created = "2026-12-11"
links = ["depends_on:int-5fdy3m"]
paths = ["crates/ktesio-model/src/branch.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

Issue #272: in a second worktree of a branch, `ktb status` names the branch's slice and its tasks under `review` (int-5fdy3m), but `ktb verify <task> --commit` there answered "unknown task": the slice's tasks are only in the planning worktree's run state, so a review's fixes could not go in on the slice's last task as the ktb-build skill says.

ac1: `verify` on a task id this checkout never planned, that a commit on this branch (past the default-branch refs `status` reads) names in `Ktesio-Task:`, checks the change and commits it as a follow-up on that task, with its task, slice and intent trailers, and counts no attempt.
ac2: that follow-up's scope is the files the slice's commits on the branch changed: other changes are left out, as for a follow-up where the slice was planned.
ac3: it reads and writes no other checkout's run state.
ac4: an id no commit on the branch names, or one whose commits are already on the default branch, is still an unknown task.
