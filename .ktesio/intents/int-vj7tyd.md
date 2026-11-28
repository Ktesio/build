+++
id = "int-vj7tyd"
kind = "intent"
title = "ktb run --intent closes a goal's gaps under a spend cap"
created = "2026-11-28"
links = ["depends_on:int-mjp867"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["run"]
+++

Work through a goal unattended: one fresh headless session per unfinished part, stopping when the goal is done, a part is not, or the spend cap is hit. A rerun resumes, since progress is derived.
ac1: `ktb run --intent ID` builds each unfinished part in `next` order, one session each, and stops when the goal is done.
ac2: it refuses to start without a cap (`--max-usd`, `--max-tokens` or `[run]` config) and makes no call once metered spend reaches it.
ac3: every call it causes is metered, including nested slice attempts and killed or timed-out ones.
ac4: a part that is not done after its session stops the goal with the reason; a rerun resumes at the first unfinished part.
