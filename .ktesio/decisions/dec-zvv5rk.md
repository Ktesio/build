+++
id = "dec-zvv5rk"
kind = "decision"
title = "verify makes no commit inside a stopped rebase, cherry-pick, revert or am"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-c06py5", "depends_on:dec-pa55dg"]
paths = ["crates/ktesio-verify/src/stopped.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

The next commit in a stopped rebase, cherry-pick, revert or `git am` belongs to that operation: it has the message and author git kept for it. So verify makes none there. With a path unmerged (status DD, AU, UD, UA, DU, AA, UU) it refuses with or without `--commit`; with every conflict added it refuses `--commit` only, and a plain verify checks the resolved tree. Unmerged paths with no operation (a `git stash pop`) are refused until each is added. The reply is `pause`: nothing runs, no outcome and no attempt, since the task did nothing wrong. It names the operation and the git command that finishes it; for a cherry-pick or revert also `--quit`, which keeps the changes for a task's own commit.

A merge is still verify's to conclude (dec-c06py5), by its own looser rule: a text file whose markers are gone counts as resolved. A rebase stopped with no commit pending (`edit`, `break`, a failed `exec`: no `MERGE_MSG`) takes verify's commits.

Narrows dec-pa55dg, which let a stopped cherry-pick or revert go in whole as a task's commit. Why: the marker check ran only during a merge, so a rebase, cherry-pick or stash pop was committed with its conflict markers under Ktesio trailers; and even a resolved one lost its message and author, and left the rebase to go on without it. Not chosen: looking for markers in every state, which says nothing of a binary or deleted file.

The operation is read from files in the git dir after one `rev-parse --git-dir`, in place of three `rev-parse` for MERGE_HEAD, CHERRY_PICK_HEAD and REVERT_HEAD: `verify --commit` starts 14 git processes, not 16. Only a reftable repo, which keeps the last two as refs, is asked.
