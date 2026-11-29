+++
id = "dec-zazkw9"
kind = "decision"
title = "Coverage is cargo-llvm-cov lines, spawned binaries included"
created = "2026-11-29"
links = ["implements:int-1kneyg"]
tags = ["unattended", "test"]
subject = "coverage-metric"
+++

Coverage is `cargo llvm-cov --workspace` line coverage, the instrumented `ktb` started by the CLI tests included.

Why: without it the workspace read 19.7%, with it 85.2%; `--fail-under-lines` checks lines. The recommended answer, taken unattended.
