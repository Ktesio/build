+++
id = "dec-c06py5"
kind = "decision"
title = "verify concludes a merge in progress, under the message given or the prepared one"
created = "2026-12-09"
links = ["implements:int-74q2qm"]
supersedes = ["dec-efsqhx"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-merge"
+++

With MERGE_HEAD present, verify checks the merged tree, refuses conflict markers and concludes the merge: no trailers but `Ktesio-Warn`, no attempt. The commit takes the `--message` given (`-F - --cleanup=strip`), else the prepared MERGE_MSG (`--no-edit --cleanup=strip`). An unfinished plan entry is refused meanwhile. Why: a merge belongs to no plan entry, and a person who names a merge's message means it; refusing it only sent them around verify (#237).
