+++
id = "dec-n8bmb7"
kind = "decision"
title = "A goal is an intent with depends_on parts; link order is build order"
created = "2026-11-29"
supersedes = ["dec-hah9e0"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-hosts/packages/skills/ktb-shape"]
tags = ["schema"]
subject = "goal-intent"
+++

No new record kind. Build order walks from intents nothing depends on (oldest first), parts in link order before their goal. `next` is the first unfinished part whose own parts are done, preferring a started one. Why: depends_on already means "rests on" and flags a goal when a part is superseded; the order is in the record, so every clone agrees. (Same choice as dec-hah9e0; the ktb-shape skill path moved with the ktb-* rename, dec-wdgbv6.)
