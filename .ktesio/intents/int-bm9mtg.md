+++
id = "int-bm9mtg"
kind = "intent"
title = "status names a slice stranded by an intent rewrite and how to close it"
created = "2026-12-11"
links = ["depends_on:dec-1tvwj2"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["status"]
+++

After a person rewrites an intent mid-build (`ktb record intent --supersedes ID` with another body), its open slice drops out of `status` and stays open in run state with nothing saying so. Whoever runs `status` next, a person or an agent, should be told the slice is stranded and how to end it (dec-1tvwj2).

Out of scope: carrying the slice to the rewritten intent (dec-vyps42); closing it automatically.

ac1: with an open slice whose intent was superseded by a record with another body, `ktb status --json` gives a `next` whose `cmd` is `ktb plan --close <slice>` and whose `why` names the slice, the superseded intent id and the live intent id.
ac2: `ktb status --left --json` lists that slice with its counts of done and unfinished tasks.
ac3: a slice whose intent was restated by status only (`--state`) is carried as before and is not reported as stranded.
ac4: after `ktb plan --close <slice>`, `status` no longer names the slice.
