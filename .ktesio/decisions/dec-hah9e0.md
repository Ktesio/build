+++
id = "dec-hah9e0"
kind = "decision"
title = "A goal is an intent that depends_on other intents; link order is build order"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-hosts/packages/skills/kb-shape"]
tags = ["schema"]
subject = "goal-intent"
+++

No new record kind or field. Build order is a depth-first walk from intents nothing depends on (oldest first), visiting depends_on intents in link order before the intent itself. `next` is the first unfinished intent whose intent dependencies are done, preferring one already started. Why: depends_on already means "rests on" and already flags the goal when a part is superseded; the order lives in the record, so every clone agrees.
