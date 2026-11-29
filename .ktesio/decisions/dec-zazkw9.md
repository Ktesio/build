+++
id = "dec-zazkw9"
kind = "decision"
title = "Coverage is cargo-llvm-cov lines, spawned binaries included"
created = "2026-11-29"
links = ["implements:int-1kneyg"]
tags = ["unattended", "test"]
subject = "coverage-metric"
+++

Coverage is line coverage from `cargo llvm-cov --workspace`, counting the `ktb` binaries the CLI tests spawn (their helpers pass `LLVM_PROFILE_FILE` through `env_clear`).

Why: most of the binary is reached only through those spawned processes; without them the workspace read 19.7%, with them 85.2%. Lines are what the 90% goal names and what `--fail-under-lines` checks. Taken as the recommended answer while the person had asked for work to continue unattended.
