+++
id = "dec-4mkd4k"
kind = "decision"
title = "A run stops unless Git confirms a clean tree or a new stash"
created = "2026-12-19"
links = ["implements:int-we32nk", "depends_on:dec-m5yge5", "depends_on:dec-azpgam"]
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs"]
tags = ["run"]
+++

A stopped task, a running task removed by a re-plan and a session ended by kill or redo at its cap use the same check. Git status covers the paths stash push would save, including untracked files and excluding .ktesio. A clean tree needs no stash. Otherwise push must report the requested message, the newest stash must have that message and a full SHA different from the previous tip, and the tree must then be clean. Keep dec-m5yge5's git stash apply <sha>.

If any check fails, stopped names the work and asks the operator to inspect git status and git stash list before resuming. Git may have saved some or all of it even if the command failed. No later task or session starts and redo grants no cap override. A nested run passes confirmed saves and failures to its goal through temporary meta entries keyed by run id. Scanning the whole stash list could attribute an older save to this run.

Why: after a failed push an independent task can commit the stopped task's edits under its own trailer, even when a re-plan removed the first task.
