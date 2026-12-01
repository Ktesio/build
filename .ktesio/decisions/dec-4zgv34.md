+++
id = "dec-4zgv34"
kind = "decision"
title = "A failed repo-wide check still blocks; the reply names the tests and the held commit"
created = "2026-12-01"
links = ["implements:int-mevyk9"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["verify"]
+++

A repo-wide command that fails after the task's own check passed still blocks the commit, as dec-c7hxq1 has it: those commands are what done means, and the Cargo scope already covers the crates a change can break. Verify says which tests failed (`failed`), why each command ran (`why`), and marks a full disk, an I/O error or a killed process as `infra` with `stop`. With `--commit` the failure gives the commit message and trailers, so a person who judges the failure noise commits by hand; ktb never commits it and the outcome stays a fail. Not chosen: a warning instead of a block (a real regression in a dependent crate would land), a commit-only `--resume` (nothing recorded a full pass), and retrying the failed command once (it repeats the whole command, up to `timeout_s` again; re-verifying already skips the cached passes).
