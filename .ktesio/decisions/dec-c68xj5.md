+++
id = "dec-c68xj5"
kind = "decision"
title = "Coverage runs in its own CI job with a 90% line floor"
created = "2026-11-29"
links = ["implements:int-1kneyg"]
paths = [".github/workflows/ci.yml"]
tags = ["test", "ci"]
subject = "coverage-ci-job"
+++

CI holds line coverage at 90% or more in a separate `coverage` job running `cargo llvm-cov --workspace --fail-under-lines 90`.

Why: instrumenting the `check` job would slow every pull request; a parallel job doesn't. The workspace stood at 96.1% when the floor was set.
