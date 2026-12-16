+++
id = "dec-zvv5rk"
kind = "decision"
title = "verify makes no commit inside a stopped rebase, cherry-pick or am"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-c06py5", "depends_on:dec-sra1ef"]
paths = ["crates/ktesio-verify/src/stopped.rs", "crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["verify"]
+++

The next commit in a stopped rebase, cherry-pick or `git am` belongs to that operation: it has the message and author git kept for it. So verify makes none there. With a path unmerged (status DD, AU, UD, UA, DU, AA, UU) it refuses with or without `--commit`; with every conflict added it refuses `--commit` only. Unmerged paths with no operation (a `git stash pop`) are refused until each is added. The reply is `pause`: nothing runs and no attempt is counted.

A revert keeps no author, only git's usual message, and `git revert --no-commit` writes `REVERT_HEAD` with nothing stopped. It is refused only with a path unmerged or, of several, with commits still in `sequencer/todo`; else the next commit is verify's. `git cherry-pick --no-commit` of several leaves no head file, only that list: while it names more commits verify refuses, and the reply brings them into the one commit, as `--continue` can't. A list whose verb is not the operation's is an older one's, left when its commit was made by hand.

The reply names the git command to go on with. For a planned task over a cherry-pick that is `--quit`, which keeps the changes for the task's commit: what `--continue` commits has no trailer, and the task would have no work left to show. `--quit` also drops the commits not picked yet, so the reply lists them and the command that picks them after. A rebase and an am have no such way out, so their commits stay outside the task.

`ktb run` asks the same before each agent starts, and after a pause: it ends the run with the slice open, also when git can't say. No task can be committed in that checkout, so more agents would cost money and mix their edits. Before an agent the operation is a person's, so the reply offers only its own `--continue` or `--abort`, never `--quit`. That holds for a revert ready to commit too, when it changes a file the task about to start does not name; one over the task's own files is taken for its work, as a paused task leaves it.

A merge is still verify's to conclude (dec-c06py5), by its own looser rule: a text file whose markers are gone counts as resolved. A merge `rebase -r` makes again is the rebase's. A rebase stopped with no commit pending (`edit`, `break`, a failed `exec`) takes verify's commits, and a revert or pick begun there is settled by its own rule. `MERGE_MSG` alone does not tell: that revert writes one too.

Why: the marker check ran only during a merge, so a rebase, cherry-pick or stash pop was committed with its conflict markers; even a resolved one lost its message and author. Not chosen: looking for markers in every state, which says nothing of a binary or deleted file. The operation is read from files in the git dir after one `rev-parse --git-dir`; only a reftable repo is asked for two of them.
