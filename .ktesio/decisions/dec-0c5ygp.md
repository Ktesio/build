+++
id = "dec-0c5ygp"
kind = "decision"
title = "A goal needs a spend cap; unreported spend stops it"
created = "2026-11-28"
links = ["implements:int-vj7tyd"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["run"]
subject = "goal-run-cap"
+++

`ktb run --intent` won't start without `--max-usd`, `--max-tokens` or `[run] max_usd`/`max_tokens`. Each session and nested slice attempt (`KTESIO_GOAL_RUN`, failing closed on an unknown id) gets a `spend` row, opened first and settled with its tokens and cost; a row a kill leaves open counts as unmetered. Spending stops at the cap, after any unmetered call, or on a missing cost under a USD-only cap. Why: unattended spend needs a hard bound that survives crashes and reruns.
