+++
id = "int-mjp867"
kind = "intent"
title = "status names the next step from committed progress"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-model/src/ops.rs"]
tags = ["status"]
+++

Answer "what's next?" with one action and its command, worked out from committed progress: acN checks, tests citing `<intent-id>#acN` and `Ktesio-Intent:` trailers. No tokens, no network.
ac1: `status` always returns `next` {action, cmd, why}, with or without records.
ac2: intent state (todo, doing, done) and missing checks come only from committed data; a fresh clone agrees.
ac3: a goal reports how many parts are done and puts its first unfinished part, in link order, first in `next`.
ac4: a newer open slice with planned tasks makes `next` the `ktb run <slice>` that resumes it.
ac5: status stays under the 20 ms cold start and spawns at most two git processes.
