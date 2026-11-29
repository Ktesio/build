+++
id = "dec-efsqhx"
kind = "decision"
title = "verify concludes a merge in progress"
created = "2026-11-29"
links = ["implements:int-s55zrc"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-merge"
+++

With MERGE_HEAD present, verify tests the merged tree, refuses conflict markers and concludes the merge under the message git wrote: no trailers, no attempt. An unfinished plan entry is refused meanwhile. Why: a merge belongs to no plan entry.
