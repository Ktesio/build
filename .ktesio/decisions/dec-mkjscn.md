+++
id = "dec-mkjscn"
kind = "decision"
title = "Coverage tests go in new test files"
created = "2026-11-29"
links = ["implements:int-1kneyg"]
tags = ["unattended", "test"]
subject = "coverage-test-files"
+++

Tests written to raise coverage go in new test files, not into test files that open pull requests are editing.

Why: three fix sessions were changing `tests/cli.rs`, `tests/update.rs` and the crates they test at the same time; new files keep every branch mergeable in any order. Taken as the recommended answer while the person had asked for work to continue unattended.
