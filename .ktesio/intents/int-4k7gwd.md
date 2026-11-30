+++
id = "int-4k7gwd"
kind = "intent"
title = "Import names tracker stories that a merge commit already landed"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

Import took sprint-status.yaml's word for every story, and a tracker that lagged the code listed four merged stories as `review` or `in-progress`.
ac1: the reply's `tracker.merged` lists each story the tracker has not marked done that a merge on HEAD names: a squash merge whose subject holds `(N-M)` and ends with a pull request number, or a merged branch named `N-M-...`.
ac2: each entry names the key, its tracker status and the merge commit.
ac3: statuses still come from the tracker; a plain commit that names a story, a reverted merge, and history from before the tracker was committed do not count.
