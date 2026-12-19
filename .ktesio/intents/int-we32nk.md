+++
id = "int-we32nk"
kind = "intent"
title = "Stop a run when Git cannot confirm it saved a task's work"
created = "2026-12-19"
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs"]
+++

A failed save can otherwise leak a stopped task's edits into the next commit.
Out of scope: changing how an operator restores a saved stash.

ac1: On failed push or uncertain lookup the run reports recovery steps and starts no further task, including after removal by a replan.
ac2: A clean tree can proceed and a successful save still reports its own SHA, without claiming or applying an older stash.
ac3: Goal redo or kill with uncertain recovery cannot start another session or grant a cap override.
