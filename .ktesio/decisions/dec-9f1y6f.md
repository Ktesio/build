+++
id = "dec-9f1y6f"
kind = "decision"
title = "A link to a superseded record is read as one to its live head"
created = "2026-11-30"
links = ["implements:int-q1x88q", "depends_on:dec-wtabcd", "depends_on:dec-hq60d9"]
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-model/src/ops.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-model/src/progress.rs", "crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A link names a record as it was when written. Readers follow it along the `supersedes` chain to the record at the end: `recall --from` walks, the index copy that packs read and import's same/changed comparison; `status` already did for intents (dec-wtabcd) and now picks the same head among intents. Of two records that supersede one, the newer (created, then id) is followed; a chain that loops has no head and is read as written. `check`'s subject chains do not follow: one resting on a superseded choice is still reported against the head, as what it rests on changed. `recall` lists each such link in `followed`. Import compares a stored link by its head, so a story restated by hand leaves its epic `same` (dec-hq60d9), and a dry run names a removed link as the record wrote it. Not chosen: writing the linking record again when its target is superseded (records are never edited, and every epic over a restated story would churn); a stored `superseded_by` field (derived data in a committed file). Why: an epic over a story restated in progress walked to the dead version.
