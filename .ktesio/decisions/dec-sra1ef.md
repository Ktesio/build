+++
id = "dec-sra1ef"
kind = "decision"
title = "verify leaves out what others staged"
created = "2026-12-16"
links = ["implements:int-nw3fv5", "depends_on:dec-jknh7p"]
supersedes = ["dec-pa55dg"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-stage-scope"
+++

verify takes only the paths it settled on before its checks, any under its `files`, its status moves and a rename's old name. When something else is staged by then, it writes the message to a file under the git dir, named by its process, and runs `git commit --only` with those paths on stdin: the rest stays staged and `left_out` names it with a flag. A path staged before verify starts is still the planned one's (dec-jknh7p), unless a sibling in its parallel group that isn't done names it. Free text, no `files` and a merge take the index as it is. A stopped cherry-pick, which dec-pa55dg let go in whole, gets no commit (dec-zvv5rk). A staged path that a sparse checkout leaves off the disk is committed as staged: git 2.30 takes `git rm --cached` of it for a deletion, so only paths gone from the tree get that.
Not chosen: dropping the staged rule (`git add` is how a needed file joins), siblings in later groups (their files hold verify, and `git add` must still take one in), a lock between concurrent verifies.
Why: one change took a sibling's review fixes under the first one's trailers (#266).
