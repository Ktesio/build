+++
id = "int-adt741"
kind = "intent"
title = "Require a successful coverage command and a valid percentage before committing"
created = "2026-12-19"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/tests/coverage_command.rs"]
+++

A percentage printed before a check fails must never authorize the commit.
Out of scope: changing which rules apply to a path.

ac1: Nonzero exit, timeout, malformed, missing, nonfinite and out-of-range percentages fail even on repeat. No commit, completed task or cached success.
ac2: A successful last percentage at or above the floor passes. CLI and MCP agree.
