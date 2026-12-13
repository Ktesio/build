+++
id = "dec-ghxnrr"
kind = "decision"
title = "Status on 400 records fails at 30 ms CPU, 80 on macOS"
created = "2026-12-13"
links = ["implements:int-7724vs"]
supersedes = ["dec-chpy3n"]
paths = ["scripts/cold-start.py", "scripts/bench_records.py", "docs/data/facts.toml"]
tags = ["bench", "perf"]
+++

`scripts/cold-start.py` times `ktb status` and `ktb recall <id>` in a git repo with 400 generated records, committed and synced with embeddings off, and prints the median CPU time (user plus system) of each. The `status` figure now has a failing limit: the script exits 1 when its median is at or over 30 ms CPU, or 80 ms on macOS, as it does when the empty-repo median reaches 20 ms wall. `COLD_START_CPU_LIMIT_MS` overrides the limit so a test can drive both outcomes in a few seconds. `recall <id>` stays measured only, and `docs/data/facts.toml` lists the `status` figure among the ceilings and `recall <id>` under `measured_only`.

Decided by Islam on 2026-12-12: add the 400-record `status` measurement as measure-only, and set the limit after a sync with nothing to do skips the write lock, the record load and the model load, and the MCP server keeps parsed records between calls on unix. Both have landed; this carries out the second half.

The figure barely moved with them, as it should: CLI `status` reads every record once per call, while those changes cut work in sync and in the MCP server. Release builds on a loaded Apple silicon Mac (load 9 to 24), 50 runs per median: 13 runs of current main gave `status` 21 to 45 ms CPU, median 28 ms, and `recall <id>` 14 to 27 ms, median 15 ms, against 33 ms and 23 ms in the first figure; run in turn with the last release, which has neither change, both landed in the same 24 to 47 ms band. Hosted CI (`ubuntu-26.04`), 40 green runs on 13 December 2026: `status` 5.2 to 12.0 ms, `recall <id>` 3.4 to 8.4 ms, in clusters set by the runner's hardware (about 5.3 ms, and 8.5 to 10.5 ms), not by the code.

Why 30 ms: CI enforces the limit on every change, so its limit comes from the CI figure, at 2.5 times the slowest median seen (12 ms). The empty-repo `status` takes about 0.9 ms there, so most of the 400-record figure is the record and git work. 30 ms fails a change that about triples that work on the slower runners and one that grows it about six times on the faster ones: reading or parsing the records again per section, per intent or per record, or a git process per record. A change that only doubles it can pass. The repo runs with embeddings off, so this figure does not cover loading the embedding model.

Why 80 ms on macOS: the same work costs three to five times the CPU on an Apple silicon Mac, and contributors run the script before they commit. 80 ms is about 1.7 times the worst local median seen (46.7 ms, and 45 ms with the test suite running beside it).

Kept from the first figure: the records are generated, not copied from this repo, because a fixed count and fixed text keep the figure comparable across changes while this repo's own records grow with every PR. Their mix follows this repo: 40% intents with three acceptance checks, 54% decisions that implement one (every tenth restates the one before), assumptions and lessons, each about a kilobyte. CPU time, not wall, because the figure must stay steady on a loaded machine and on hosted runners.

Not chosen: one 80 ms limit everywhere, which on CI fails only about a fifteenfold growth in the record work; 25 ms everywhere, which fails every run on the Mac; a ratio to the empty-repo `status` in the same run, a new figure with its own noise; a limit on `recall <id>`, which the decision does not name; timing a clone of this repo, whose record count and text change in every PR.
