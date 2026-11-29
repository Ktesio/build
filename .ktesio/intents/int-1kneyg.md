+++
id = "int-1kneyg"
kind = "intent"
title = "Line coverage stays at or above 90%"
created = "2026-11-29"
paths = ["crates", ".github/workflows/ci.yml"]
tags = ["test"]
+++

Line coverage of the workspace, counted by `cargo llvm-cov --workspace` with the binaries the CLI tests spawn, stays at or above 90%.

ac1: the CLI test helpers that clear the environment pass `LLVM_PROFILE_FILE` through, so `cargo llvm-cov` counts the `ktb` they spawn and writes no profile into a test repo.
ac2: `cargo llvm-cov --workspace` reports at least 90% of lines covered.
ac3: CI fails a pull request that takes line coverage under 90%.
