+++
id = "dec-n9t51z"
kind = "decision"
title = "Counts of work per command are held to their exact value, with no counter in the released ktb"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-ghxnrr"]
paths = ["crates/ktesio-cli/tests/ops_counts.rs", "scripts/syscalls.py", "crates/ktesio-index/src/sync.rs", "crates/ktesio-context/src/lib.rs"]
tags = ["bench", "perf", "test"]
+++

Four counts stand at what `ktb` does today, each at two repo sizes, and a test fails when one goes up or down:

- record files parsed per command: `ops_counts.rs`, through `Repo::parsed`;
- files whose module edges are computed, and rows the vector sweep reads, after a one-file edit: `one_edit_counts` in ktesio-index;
- vectors scored per pack and per record search: `vectors_scored_per_search` in ktesio-context;
- open, stat and read calls per record for `status`, `recall <id>` and a sync with nothing to do: `scripts/syscalls.py`, with `strace`, in CI's Linux job.

Why: the same build's CPU time differs twofold between CI runs, so a limit in milliseconds lets a doubling pass; a count does not move unless the code does. Exact, as `spawns.rs` is for git processes: a cap left high after a fix lets the count slip back unseen. The change that cuts a count lowers its cap.

System calls are compared as the difference between 400 and 4,000 records, over 3,600. Start-up, the libraries and the C library's choices cost the same at both sizes and drop out, so the figure is a whole number: today 1 open, 3 stats and 2 reads per record for `status` and `recall <id>`, 1 stat for the sync.

The counters in ktesio-index and ktesio-context are `cfg(test)`, so the released binary has none.

Not chosen: a hidden environment variable that makes `ktb` write its counters at exit, which is release code kept for tests; a cap on the ratio of two totals, which start-up calls blur.
