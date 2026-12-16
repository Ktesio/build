+++
id = "int-asf52b"
kind = "intent"
title = "CI gates fail on the change under test and on nothing else"
created = "2026-12-16"
paths = [".github/workflows/ci.yml", "scripts/bench-recall.py"]
tags = ["ci", "bench", "test"]
+++

CI fails for reasons that are not the change (new records move the recall floors, one broken profile file fails coverage) and misses what is: work that grows with the repo, a macOS break, a release binary that only ran `--version`, a vulnerable or yanked crate. Gates should fail on the change under test and on nothing else.

Out of scope: the product fixes these gates guard, and pinning the Rust toolchain.

- ac1: the recall and pack floors in `scripts/bench-recall.py` apply to a clone of this repo at the commit pinned in `scripts/bench-recall.json`, read with the `ktb` under test; records added later leave those figures unchanged, and a ranking that gets worse still fails. The pinned commit is on main, and is fetched with depth 1 when the checkout lacks it.
- ac2: the same script prints the figures on HEAD as hits out of questions with the headroom over each floor, and warns at one question or less, without failing.
- ac3: the coverage job drops a `.profraw` file that `llvm-profdata` cannot read, names it, and reports coverage from the rest; a failing test still fails the job.
- ac4: every pull request and a daily run check `Cargo.lock` for advisories, yanked crates and crates from outside crates.io, and fail on one.
- ac5: the schema tokens `ktb doctor` prints are those of the minified tools the server sends, as the budget test counts them.
- ac6: `scripts/bench-scale.py` prints CPU and memory of the main commands on many records, many files and a fresh worktree, small on each pull request and large weekly, and exits 1 when a scaling ratio is over its limit and 0 under it.
- ac7: tests count records parsed, edges recomputed, vectors swept and scored, and on Linux system calls at 400 and 4,000 records, against caps set to today's counts; a count that goes up or down fails.
- ac8: the pinned recall figures with the model on and off, and Linux figures for 2,000 and 10,000 records, are in `scripts/bench-recall.json` and `docs/data/facts.toml`.
- ac9: CI runs the `ktesio-model` and `ktesio-verify` tests and `scripts/bench-e2e.py` on macOS.
- ac10: a smoke script runs the main commands of each built release binary before it is uploaded, and CI runs the same script on every pull request.
- ac11: after a release is published, a workflow installs it through each channel and updates to it from the version before.
- ac12: a push to main does not cancel the run before it; msrv, coverage and windows are required checks; a release waits for a green `ci` on its commit.
- ac13: benchmark figures are kept per main commit, and binary size and peak memory, measured on the CI runner, fail past their baseline.
- ac14: a test fails when the minimum Rust in `ci.yml` differs from `rust-version` in `Cargo.toml`.
- ac15: the test that a check's background process does not hold up verify has a bound a loaded runner meets and a verify that waited would not; the scan test that failed once says which blob was read when it fails.
- ac16: test helpers write executables from a child process, and a test fails when one is written in-process.
- ac17: `scripts/chaos.py` kills ktb during sync, record and plan many times, then fails unless status and sync pass, the index is intact and no temp file is left.
