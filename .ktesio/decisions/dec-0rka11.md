+++
id = "dec-0rka11"
kind = "decision"
title = "pack syncs first and caches by index generation"
created = "2026-11-26"
paths = ["crates/ktesio-context"]
subject = "pack-freshness"
+++

Every pack call runs an incremental sync (a stat pass when nothing changed, ~10 ms at 100k lines) so agents never get a stale pack, then looks up the pack cache keyed by (args, budget, generation). The generation is bumped by any sync that changed files, records or vectors, and bumping clears the pack cache. Measured on a 105k-line repo: new pack ~14 ms wall, cached ~9 ms, after an edit ~22 ms.
