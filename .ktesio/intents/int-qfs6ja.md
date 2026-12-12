+++
id = "int-qfs6ja"
kind = "intent"
title = "Phase 0 guards and recall ranking"
created = "2026-12-12"
paths = ["crates/ktesio-cli/tests/**", "crates/ktesio-hosts/tests/**", "scripts/cold-start.py", "scripts/bench-pack.py", "crates/ktesio-context/src/lib.rs"]
tags = ["test", "bench"]
+++

Guards that measure before the performance and resilience work changes anything, plus room in recall ranking. Today nothing caps how many git processes a command spawns, the cold-start check never loads records (it runs on an empty repo), no benchmark times a sync that has nothing to do, each test run leaves hundreds of megabytes of temp repos behind, and recall hit@5 sits on its floor, so any new record can push it under.

Out of scope: lowering the spawn caps or the timings themselves (later work does that against these guards).

- ac1: a test puts a logging `git` shim on PATH and fails when status, pack, `recall --text`, `recall <id>`, sync, check, digest, plan or verify spawns more git processes than today's count.
- ac2: the cold-start script also times `status` and `recall <id>` in a repo with 400 or more records and prints the CPU figure; `docs/data/facts.toml` shows it, and nothing fails on it yet.
- ac3: `scripts/bench-pack.py` prints a line for a sync with no change and one for 8 parallel `recall --text` calls.
- ac4: every test that makes a temp repo removes it when it ends, also when it fails, and terminal harnesses turn off the update check, so `cargo test --locked` leaves no `ktesio-*` or `kt-*` folder in the temp dir.
- ac5: full-text recall ranks only live records, kept only if bench-recall hit@5 reaches 49/58 with the model, hit@1 stays at or above 62% and the `--model off` run does not drop; a decision records the result either way.
