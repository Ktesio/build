+++
id = "int-a3aqb8"
kind = "intent"
title = "verify --commit takes a commit message"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["verify"]
+++

`verify --commit` always wrote its own commit message, so a review fix whose message should say what was fixed had to be amended by hand.
ac1: `ktb verify TASK --commit --message TEXT` (`-m`, or `-` to read it from stdin) commits under that message, its first line the subject, with the Ktesio trailers still added.
ac2: the MCP `verify` tool takes the same `message`, and every tool schema stays inside the budget.
ac3: a message without `--commit`, or during a merge, is refused before anything runs.
