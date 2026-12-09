+++
id = "int-74q2qm"
kind = "intent"
title = "verify --commit takes a commit message, for a merge too"
created = "2026-12-09"
supersedes = ["int-a3aqb8"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["verify"]
+++

`verify --commit` always wrote its own commit message, so a review fix whose message should say what was fixed had to be amended by hand. A merge concluded through verify could only keep its "Merge branch ..." message, so a merge that needed a descriptive message had to go around verify (#237).
Out of scope: trailers on a merge beyond `Ktesio-Warn`.
ac1: `ktb verify ID --commit --message TEXT` (`-m`, or `-` to read it from stdin) commits under that message, its first line the subject, with the Ktesio trailers still added.
ac2: the MCP `verify` tool takes the same `message`, and every tool schema stays inside the budget.
ac3: a message without `--commit` is refused before anything runs.
ac4: `ktb verify merge --commit --message TEXT` during a merge concludes it under TEXT instead of MERGE_MSG, with no trailers but `Ktesio-Warn`; without a message it keeps MERGE_MSG.
