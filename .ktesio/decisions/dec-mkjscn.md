+++
id = "dec-mkjscn"
kind = "decision"
title = "Coverage tests go in new test files"
created = "2026-11-29"
links = ["implements:int-1kneyg"]
tags = ["unattended", "test"]
subject = "coverage-test-files"
+++

Tests added to raise coverage live in new `crates/*/tests/*.rs` targets, never in a test target an open pull request edits.

Why: three fix branches were changing `tests/cli.rs` and `tests/update.rs` at once; new targets merge in any order. The recommended answer, taken unattended.
