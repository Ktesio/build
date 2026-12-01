+++
id = "dec-av3m1p"
kind = "decision"
title = "A per-run verify timeout that never reaches the repo"
created = "2026-12-01"
links = ["implements:int-k2wyh0"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["verify"]
+++

The check timeout for one verify is `--timeout S`, else `KTESIO_VERIFY_TIMEOUT_S`, else `[verify] timeout_s`. Neither override touches a file, so `--commit` can't sweep it into the task. A stopped check gets `timeout: true` in `ran` and a failure that opens with `timed out` and names both overrides; `next` still follows the attempt count, since a loop in the code also times out. Why: on a host with a load average near 400 no fixed setting fits, and editing ktesio.toml for one run ended up in the commit. The MCP schema does not list `timeout` (its token budget is spent): over MCP, set the variable in the server's environment. Not chosen: a budget scaled by load average, or one that waits while output still arrives.
