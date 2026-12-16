+++
id = "dec-tbrb4j"
kind = "decision"
title = "Growth with the repo is measured small on each pull request and large weekly, and limits are ratios"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-ghxnrr"]
paths = ["scripts/bench-scale.py", "scripts/bench_records.py", ".github/workflows/scale.yml"]
tags = ["bench", "perf", "ci"]
+++

`scripts/bench-scale.py` runs the main commands on two generated repos at a small and at larger sizes: one with more and more records, one with more and more source files that use each other's symbols, plus a fresh `git worktree` of that one. It prints median CPU and peak memory per command and size, and ratios: a command's CPU over its CPU at the smallest size, and a new worktree's first sync over the repo's own first sync.

- `ci` runs the small tier (400 and 2,000 records, 500 and 5,000 files) on every pull request.
- `scale.yml` runs the full one (10,000 records, 50,000 files, with the model off and on) weekly, on demand for a branch, and when the benchmark changes.
- Limits are on ratios, in `LIMITS`. It starts empty: every figure is measured only. The change that stops a command growing with the repo adds its ratio with it, from the figures CI prints.

Why: no fixture had over 400 records or 134 files, so work that grows with the repo could not show in CI, and dec-ghxnrr says itself that a doubling can pass its limit. A ratio of two figures from one run cancels the runner's speed, which moves the same code's CPU twofold between runs; a limit in milliseconds at 2,000 records would need that much slack.

Peak memory is what `wait4` reports. On Linux it starts at the memory of the process that started `ktb`, the script's own, so the script prints that floor and a peak at the floor says nothing about `ktb`.

Not chosen: limits from today's figures, which the performance work would have to move at once; the full tier on each pull request, which takes minutes; copying a real repo, whose size and text change.
