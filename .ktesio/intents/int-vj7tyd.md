+++
id = "int-vj7tyd"
kind = "intent"
title = "ktb run --intent drives a goal to done under a hard cap"
created = "2026-11-28"
links = ["depends_on:int-mjp867"]
paths = ["crates/ktesio-cli/src/runner.rs"]
tags = ["run"]
+++

A goal with several intents should run unattended, one fresh host session per intent so context never piles up, and stop on its own: when the goal is done, when an intent does not finish, or when the spend cap is reached. Rerunning picks up where it stopped because progress is derived, not stored.
Out of scope: running intents in parallel.
ac1: `ktb run --intent ID` builds each unfinished intent the goal depends on, in `next` order, one headless host session each, and stops when the goal is done.
ac2: it refuses to start without a cap (`--max-usd`, `--max-tokens` or `[run]` config), and stops before any call once the goal's metered spend reaches it.
ac3: spend is metered in state for every call it causes: planning sessions, nested `ktb run` attempts, and attempts that were killed or timed out.
ac4: an intent that is not done after its session stops the goal run with the reason; rerunning resumes at the first unfinished intent.
