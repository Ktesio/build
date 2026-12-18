+++
id = "dec-b2wtst"
kind = "decision"
title = "Bound built_on adding-commit walk with --since and unbounded fallback"
created = "2026-12-17"
links = ["implements:int-5npzcx", "depends_on:dec-cz1jfa", "depends_on:dec-tz9mg0"]
paths = ["crates/ktesio-model/src/impact.rs", "crates/ktesio-model/src/util.rs"]
tags = ["perf"]
+++

In `crates/ktesio-model/src/impact.rs` (`walk`), finding the commit that added a superseded decision's file (`git log --diff-filter=A --format=%H -n1 -- <path>`) first passes `--since=<created - 1 day>T00:00:00Z` whenever `d.meta.created` is a valid calendar `YYYY-MM-DD` (computed with UTC civil-day math in `util.rs`, no new crate). If that bounded walk returns empty (clock skew, backdated/amended commit, or an uncommitted decision), `walk` falls back to the unbounded `git log --diff-filter=A` walk.

Why: `--diff-filter=A -n1` walks newest-first until the first matching add commit (reaching the root of history for early or uncommitted decisions), so without `--since` superseding a decision scans far back into git history. The one-day UTC margin covers clock skew and normal commits, while the fallback keeps backdated and uncommitted decisions exact.

Not chosen: trusting `--since` without a fallback (would misread a backdated or amended adding commit as uncommitted); adding a date crate for a one-day subtraction.
