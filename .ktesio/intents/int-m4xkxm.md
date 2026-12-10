+++
id = "int-m4xkxm"
kind = "intent"
title = "plan warns when a check runs part of a suite that enforces coverage"
created = "2026-12-10"
paths = ["crates/ktesio-guard/src/vet.rs", "crates/ktesio-guard/src/coverage.rs"]
tags = ["plan"]
+++

A task's check ran four files of a vitest suite whose config enforces 95% coverage (#246). Every test passed, the part run covered about 20%, and the check exited non-zero; plan gave no warning, so verify spent an attempt on a check that could never pass. A check is cheaper to fix when the plan is written.
Out of scope: changing verify's retry on a coverage-only failure; runners other than vitest, jest and pytest; a directory picked by a workspace filter (`pnpm --filter web`), which plan cannot resolve.
ac1: plan warns when a task's check runs part of a vitest, jest or pytest suite (test files, or a filter by name or change) whose config in the directory the runner starts in sets a coverage threshold with coverage on, naming the config and the runner's flag that switches coverage off for one run
ac2: the whole suite, a test folder, a check that already switches coverage off or sets the threshold to zero, a config without a threshold or with coverage off, and a directory outside the repo give no such warning
ac3: the warning comes back in plan's `warn` and never blocks the plan
