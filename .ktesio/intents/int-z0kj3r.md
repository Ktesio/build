+++
id = "int-z0kj3r"
kind = "intent"
title = "Require positive evidence before completing an unchanged check task"
created = "2026-12-19"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/tests/check_evidence.rs"]
+++

Checking nothing must not complete an unchanged check task.
Out of scope: imposing an explicit task command on projects with applicable checks.

ac1: An empty check, no detected commands, or a failing warning alone leaves the task unfinished with amendment guidance, no paid retry and no commit.
ac2: Successful applicable checks including configured commands, real controls and valid cached passes still complete a no-change task. Changed tasks keep ordinary verification.
