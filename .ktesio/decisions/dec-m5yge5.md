+++
id = "dec-m5yge5"
kind = "decision"
title = "Stopped work's stash named by its commit sha"
created = "2026-12-13"
links = ["implements:int-ed2rw5"]
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs"]
tags = ["run"]
+++

When `ktb run` stops a task, or a goal session is killed or redone at its cap, it stashes the uncommitted work and names that stash by the stash commit's sha: a task's `stash` field and each `stashes` entry of a goal run hold the sha, and the docs and the human screen say `git stash apply <sha>` to restore it (decided by Islam in the 2026-12-12 performance plan, question 10). A stash counts only when `git stash push` reports saving under the task's message and the newest stash carries that message, so "No local changes to save" never claims an older stash.

Why: the position `stash@{0}` was hard-coded, so when two tasks stopped in one run both named `stash@{0}`, which after the second push is the second task's work; `git stash pop` on it restored the wrong task.

Not chosen: keeping `stash@{n}` and computing each position at reply time, which still moves with any later stash or drop; a ref per task under `refs/ktesio/`, which `git stash list` does not show. The field keeps its name, so a reader that printed it still prints something to pass to `git stash apply`; one that ran `git stash pop` on it must use `apply` now, since `pop` takes only a stash entry.
