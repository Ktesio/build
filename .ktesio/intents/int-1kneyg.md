+++
id = "int-1kneyg"
kind = "intent"
title = "Line coverage stays at or above 90%"
created = "2026-11-29"
paths = ["crates", ".github/workflows/ci.yml"]
tags = ["test"]
+++

Workspace line coverage, as `cargo llvm-cov --workspace` measures it, stays at or above 90%.

ac1: test helpers that call `env_clear()` pass `LLVM_PROFILE_FILE` on to `ktb`, so llvm-cov counts its lines.
ac2: `cargo llvm-cov --workspace` reports at least 90% of lines covered.
ac3: CI fails a pull request that takes line coverage under 90%.
