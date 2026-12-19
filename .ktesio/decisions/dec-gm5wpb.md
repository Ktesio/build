+++
id = "dec-gm5wpb"
kind = "decision"
title = "An unchanged check task needs a passing command"
created = "2026-12-19"
links = ["implements:int-z0kj3r", "depends_on:dec-63pvbj", "depends_on:dec-k0bk19"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

For a planned `check` task with no changes and no blocking failure, verify looks for a successful command in `ran` after controls. A repo command, rule, control or cached pass on the same tree can supply the proof. Ignore blank lines, comments and literal shell placeholders (`:`, `true`, `exit 0`). Verify trusts other commands without trying to interpret scripts.

An empty run or failed warnings alone used to mark the task done. Now verify records a failed attempt and stops with guidance to amend the task or configure repo checks. A retry would spend another host attempt on the same plan. A blocking failure keeps its own reason and retry policy. Tasks with changes follow the usual rules.
