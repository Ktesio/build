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

`ktb run --intent` refuses to start without `--max-usd`, `--max-tokens` or `[run] max_usd`/`max_tokens`. Each session it starts, and each attempt of a nested `ktb run` (found through `KTESIO_GOAL_RUN`, failing closed when that names no running run), is written to the `spend` table before it starts and settled after; a call killed before it reports stays unmetered. Nothing new starts once the sum reaches the cap, or once any call went unmetered (or reported no cost under a USD-only cap). Why: an unattended run must not spend without a bound, and spend has to survive a crash and a rerun.
