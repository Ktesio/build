+++
id = "int-7724vs"
kind = "intent"
title = "CPU limit for status on 400 records"
created = "2026-12-13"
paths = ["scripts/cold-start.py", "crates/ktesio-cli/tests/cold_start_records.rs", "docs/data/facts.toml"]
tags = ["bench", "perf"]
+++

The cold-start script times `ktb status` on 400 generated records and prints its median CPU time, but nothing fails on it (dec-chpy3n), so a change that makes status load or parse records several times per call would pass CI. Islam decided on 2026-12-12 to set that limit once the no-op sync and the MCP record cache had landed; both have.

Out of scope: a limit on `recall <id>`, which stays measured only, and the no-op sync and parallel recall figures that `scripts/bench-pack.py` prints.

- ac1: `scripts/cold-start.py` exits 1 when the median CPU time of `status` on 400 records is at or over its limit (30 ms, 80 ms on macOS, or `COLD_START_CPU_LIMIT_MS`), says so on the 400-record line, and still exits 0 when both that figure and the empty-repo median are under their limits; `docs/data/facts.toml` lists the figure among the ceilings with its limit.
