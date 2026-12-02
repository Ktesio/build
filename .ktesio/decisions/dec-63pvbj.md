+++
id = "dec-63pvbj"
kind = "decision"
title = "A check task with no change is done without a commit"
created = "2026-12-02"
links = ["depends_on:dec-6sjths", "implements:int-dfqkdr"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-no-change"
+++

dec-6sjths stands for every task but one kind: a task the plan or triage gave kind `check` proves something and changes nothing, so with no change it passes on its checks, is done, and `--commit` commits nothing. `kind_of` never guesses `check` from a goal, so only a planner's word opens it. It runs a detected `cargo test` for the whole workspace, since no change scopes it, and a change in files it does not name still fails. A `check` task with changes is verified and committed like any task. The planner's kind is trusted, as `files` already are. Not chosen: passing any task that names no files and changed nothing, which brings back the no-op pass dec-6sjths closed; a flag on `verify`, which costs MCP schema tokens.
