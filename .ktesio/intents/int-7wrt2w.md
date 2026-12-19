+++
id = "int-7wrt2w"
kind = "intent"
title = "Catch file and record ranking regressions on pre-change snapshots"
created = "2026-12-19"
links = ["depends_on:int-qeq355"]
paths = ["scripts/bench-recall.py", "scripts/bench-holdout.py"]
tags = ["bench"]
+++

A developer starting a change needs the implementation files and the governing records before any patch exists. Replaying a merged change on its parent keeps the solution out of the index.

Out of scope: changing production ranking, benchmark targets, floors or default budgets.

ac1: Reproduce the frozen twenty parent snapshots from local history. Check that the selected model is active, each expected path exists and no later work is indexed. Report unavailable history separately from a retrieval miss.
ac2: Report first, any top-five and all top-five file hits, paired gains and losses, and record ranks on the pinned, release and independent suites. Include a multi-file case where only one expected file appears.
ac3: A test with a solution-only query term proves it cannot contribute to retrieval on the parent. A second test rejects using changed paths as hints. Supply neither answer labels nor future records to the candidate.
