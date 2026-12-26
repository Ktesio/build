+++
id = "int-bz39sc"
kind = "intent"
title = "Control workflow writes and recover the approved goal"
created = "2026-12-26"
paths = ["crates/ktesio-cli/src/workflow.rs"]
+++

Check scope, freshness, exceptions and deployment authorization at execution time. Block unsupported execution and explain the safe next step.
Out of scope: independent changes outside this milestone.
ac1: Controlled execution rejects stale workers, changed approvals, missing evidence and unsafe release or deployment paths.
