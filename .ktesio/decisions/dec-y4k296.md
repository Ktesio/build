+++
id = "dec-y4k296"
kind = "decision"
title = "plan warns when a check runs part of a suite under a coverage threshold"
created = "2026-12-10"
links = ["implements:int-m4xkxm"]
paths = ["crates/ktesio-guard/src/coverage.rs"]
tags = ["plan"]
subject = "check-vetting-coverage"
+++

plan's check vetting reads the config of a test runner a check starts (vitest, jest, pytest) in the directory it starts in (the repo root, a relative `cd`, or `--dir`, `--root`, `--rootDir`, `--prefix`, `-C`; a `--config` or `-c` file outright) and warns when the check picks part of the suite (a test file, or a filter by name or change; a folder counts as whole) and the config sets a coverage threshold with coverage on (vitest `coverage.enabled: true`, jest `collectCoverage: true`, or `--coverage` in the check; pytest's `--cov-fail-under` always). The warning names the config and the runner's flag that switches coverage off for one run. A check that already switches coverage off or sets the threshold to zero is quiet; so is a directory outside the repo or unknown, and a workspace filter plan cannot resolve. Configs over 1 MiB or not regular files are not read. Why: heronis.run's part run of a vitest suite at 95% passed every test and exited non-zero, and verify spent an attempt on it (#246). Not chosen: a distinct `verify` reply for a coverage-only failure, which reads runner output per runner and still costs the attempt; running the check at plan time, which vetting never does.
