+++
id = "int-dfqkdr"
kind = "intent"
title = "A check task that changes nothing is done without a commit"
created = "2026-12-02"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

A task whose job is to prove something (run every lane after a merge) passed its check, then failed with "the task's work is missing" because it changed no file, and could only be closed as abandoned with `plan --close`.

ac1: a planned task the plan or triage gave kind `check` that changed nothing passes when its checks pass, is marked done, and `--commit` makes no commit and says so in `flags`.
ac2: such a task whose check fails is not done.
ac3: a task of any other kind, or one whose kind was guessed from its goal, still fails with no change; a `check` task with changes is verified and committed like any task.
