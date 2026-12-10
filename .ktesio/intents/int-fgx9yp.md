+++
id = "int-fgx9yp"
kind = "intent"
title = "verify holds a commit that would leave out a tracked change its checks ran with"
created = "2026-12-09"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

`ktb verify ID --commit` ran the checks on the whole working tree, then committed only the files it named and listed five tracked changes in `left_out`; the commit failed type-check on its own (#245).
Out of scope: new untracked files and records the commit leaves out; a merge.
ac1: with `--commit`, a planned task whose checks passed while a tracked change outside its files was in the tree, not a record and not a file a sibling in its parallel group names while not done, is not committed: `pass` false, `next` pause, no attempt counted, nothing staged; the failure names the change, says to stage it, and gives the message for a hand commit.
ac2: once that change is staged, the next verify commits it with the rest, and a check that passed with the same command is not run again.
ac3: a new untracked file, a record the slice did not write, a sibling's file in the same parallel group, and a commit of records alone still go as before without a hold, and a verify without `--commit` passes.
ac4: a fix after the slice is done that also edits a tracked file no step of it names is held the same way.
