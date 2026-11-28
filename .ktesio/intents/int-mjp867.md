+++
id = "int-mjp867"
kind = "intent"
title = "status says what's next, from records alone, at near-zero cost"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-model/src/ops.rs"]
tags = ["status"]
+++

Anyone (a person or a host session) asking "what's next?" gets one action and the command for it, without a model reading the repo. Progress is derived from what is committed: intents and their acceptance checks, tests that cite `<intent-id>#acN`, and `Ktesio-Intent:` trailers, so every clone shows the same answer. Local run state only adds a resume hint.
Out of scope: tracker sync, anything that needs the network.
ac1: `ktb status --json` (MCP `status`) always has `next` with `action`, `cmd` and `why`, in a repo with or without records.
ac2: an intent's state (todo, doing, done) and its missing acceptance checks come only from committed records, test citations and commit trailers; a fresh clone reports the same.
ac3: an intent that depends_on other intents (a goal) reports how many are done and puts its first unfinished dependency, in link order, before itself in `next`.
ac4: a newer open slice with planned tasks makes `next` the `ktb run <slice>` that resumes it.
ac5: `ktb status` stays under the 20 ms cold start budget and spawns at most two git processes.
