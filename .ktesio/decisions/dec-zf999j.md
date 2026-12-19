+++
id = "dec-zf999j"
kind = "decision"
title = "A successful retry clears its stop for the rest of the slice run"
created = "2026-12-19"
links = ["implements:int-a77wpn"]
paths = ["crates/ktesio-cli/src/runner.rs"]
tags = ["run"]
+++

Start with the stopped tasks in the slice. Propagate their blocks in dependency order before filtering for a single task, so asking for C alone still sees a stopped A through B. A preview reports skipped tasks without saving those skips. Only a real run that finishes the prerequisite clears its block, so dependents can run in that same invocation. A failed or paused retry keeps them blocked.

Previously a preview changed planned tasks to skipped, and a successful retry left the old stop in memory until the next run. Treating every retry as a success up front would also let a preview promise work that is still blocked.
