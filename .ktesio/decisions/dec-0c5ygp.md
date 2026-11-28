+++
id = "dec-0c5ygp"
kind = "decision"
title = "Goal runs need a spend cap and meter every call in state"
created = "2026-11-28"
links = ["implements:int-vj7tyd"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["run"]
subject = "goal-run-cap"
+++

`ktb run --intent` refuses to start without `--max-usd`, `--max-tokens` or `[run] max_usd`/`max_tokens`. Each session it starts, and each attempt of a nested `ktb run` (found through `KTESIO_GOAL_RUN`), writes its tokens and cost to the `spend` table, killed or timed-out calls included; nothing new starts once the sum reaches the cap, so a run overshoots by at most the calls in flight: one attempt and the session that started it. A USD cap alone stops when a call reports no cost. Why: an unattended run must not spend without a bound, and spend has to survive a crash and a rerun.
