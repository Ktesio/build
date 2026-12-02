+++
id = "int-k2wyh0"
kind = "intent"
title = "Give one verify more time without editing ktesio.toml"
created = "2026-12-01"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/run.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["verify"]
+++

A check that needs longer than `[verify] timeout_s` on a loaded machine could only get more time by editing ktesio.toml, which `verify --commit` then committed with the task, and its kill read like a red test.
ac1: `ktb verify TASK --timeout S` gives each check S seconds for that verify only, over `[verify] timeout_s`, and writes nothing to the repo.
ac2: `KTESIO_VERIFY_TIMEOUT_S` does the same for every verify in its process (MCP, `ktb run`); `--timeout` wins over it, and a value that is not seconds above 0 is refused before anything runs.
ac3: a check stopped at the timeout is marked `timeout` in `ran`, and the failure opens with `timed out`, the seconds, and both overrides; a check that fails on its own has neither.
ac4: `ktb verify merge --commit` takes the same overrides.
