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

CI holds line coverage at 90% or more in a `coverage` job of its own: `cargo llvm-cov --workspace --fail-under-lines 90`, with cargo-llvm-cov installed by `taiki-e/install-action` pinned by commit SHA, like every action here.

Why: the `check` job already runs the build, tests and four benchmarks; instrumenting it would slow every PR. A separate job runs in parallel. The floor is the goal Islam set (2026-11-29); the workspace measured 96.1% when it was added, so ordinary changes have room. A test that lowers coverage is caught on its PR, not after a release.
