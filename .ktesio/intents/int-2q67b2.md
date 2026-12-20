+++
id = "int-2q67b2"
kind = "intent"
title = "Keep workflow regression coverage in one test executable"
created = "2026-12-20"
paths = ["crates/ktesio-cli/tests/support/verify_repo.rs"]
tags = ["test"]
+++

Six additional CLI test executables include the same private Git fixture. Keep the existing six-target verification pilot and its behavior unchanged. Limit the cost of the new tests.

Out of scope: converting existing suites, changing product behavior or dropping assertions.

ac1: Keep all 22 new cases across digest, record, UTC dates, risk and sibling worktrees. Retain their checks, independent setup, HOME, Git configuration and cleanup.
ac2: Compile the new scenarios in one test executable. Compare its size, CPU and count to the six separate test executables on the same inputs.
ac3: Run the combined scenarios repeatedly and run the original six verification targets unchanged. Keep the trial only if it reduces measured cost and preserves results.
