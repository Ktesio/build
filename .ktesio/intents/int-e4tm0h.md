+++
id = "int-e4tm0h"
kind = "intent"
title = "verify commits only the task's files; re-planning keeps task ids"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["verify"]
+++

Field feedback from a migrated repo: verify swept old drafts into a commit, cut the failing test out of its output, ran checks unlike the shell did, and a re-plan re-issued every task id.
ac1: `verify --commit` leaves out untracked files that predate the slice and that no task names, and stops when no plan can tell whose they are.
ac2: a failed command's whole output is saved under `.ktesio/cache/logs/`, and `failure` leads with the failure lines and names the file.
ac3: `[verify] env`, `detach` and `detect` set the commands' environment and switch the detected commands off.
ac4: re-planning a slice keeps the id of each task it still has and leaves done tasks alone; `amend` changes one task.
ac5: plan tasks take an `id`, and `depends` names earlier tasks by index or id; ktb-build shows the format.
