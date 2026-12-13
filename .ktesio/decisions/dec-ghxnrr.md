+++
id = "dec-ghxnrr"
kind = "decision"
title = "Status on 400 records fails at 80 ms CPU"
created = "2026-12-13"
links = ["implements:int-7724vs"]
supersedes = ["dec-chpy3n"]
paths = ["scripts/cold-start.py", "docs/data/facts.toml"]
tags = ["bench", "perf"]
+++

`scripts/cold-start.py` times `ktb status` and `ktb recall <id>` in a git repo with 400 generated records, committed and synced with embeddings off, and prints the median CPU time (user plus system) of each. The `status` figure now has a failing limit: the script exits 1 when its median is at or over 80 ms CPU, as it does when the empty-repo median reaches 20 ms wall. `COLD_START_CPU_LIMIT_MS` overrides the limit so a test can drive both outcomes in a few seconds. `recall <id>` stays measured only, and `docs/data/facts.toml` lists the `status` figure among the ceilings and `recall <id>` under `measured_only`.

Decided by Islam on 2026-12-12: add the 400-record `status` measurement as measure-only, and set the limit after a sync with nothing to do skips the write lock, the record load and the model load, and the MCP server keeps parsed records between calls on unix. Both have landed; this carries out the second half.

The figure barely moved with them, as it should: CLI `status` reads every record once per call, while those changes cut work in sync and in the MCP server. Release builds on a loaded Apple silicon Mac (load 9 to 24), 50 runs per median: 13 runs of current main gave `status` 21 to 45 ms CPU, median 28 ms, and `recall <id>` 14 to 27 ms, median 15 ms, against 33 ms and 23 ms in the first figure; run in turn with the last release, which has neither change, both landed in the same 24 to 47 ms band. Hosted CI (`ubuntu-26.04`), 40 green runs on 13 December 2026: `status` 5.2 to 12.0 ms, `recall <id>` 3.4 to 8.4 ms, in clusters set by the runner's hardware, not by the code.

Why 80 ms: about 1.7 times the worst local median seen (46.7 ms, and 45 ms with the test suite running beside it), and about 6.7 times the slowest CI median. CPU time on this Mac runs three to five times the hosted runner's, and the script must pass in both places, since contributors run it before they commit. It catches changes that multiply the per-call record work: reading or parsing the records again per intent or per record, a git process per record, or loading the embedding model in `status`. A change that only doubles it passes on CI; that is the price of one limit for both machines.

Not chosen: 25 ms from the CI figure, which fails every run on this Mac; a ratio to the empty-repo `status` in the same run, tighter across machines but a new figure with its own noise; a limit on `recall <id>`, which the decision does not name.
