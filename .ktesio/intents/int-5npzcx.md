+++
id = "int-5npzcx"
kind = "intent"
title = "Persist per-entry record cache and bound built_on history walk"
created = "2026-12-17"
paths = ["crates/ktesio-model/src/rec_cache.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-model/src/ops.rs", "crates/ktesio-model/src/impact.rs"]
tags = ["perf"]
+++

CLI read commands parse every record file on every call, and superseding an early decision walks git history back to the commit that added it. Persist parsed records per kind and entry under `.ktesio/cache/records-<kind>`, drop the duplicate lstat on record reads, give `recall <id>` a fast path over the cache, and bound the `built_on` adding-commit walk with `--since` and a fallback.

- ac1: a second `ops::status` in a fresh `Repo` gives `parsed() == 0`, and editing one record gives `parsed() == 1`
- ac2: a racy mtime (same second as the cache write or within 2 s of now) forces a fresh read
- ac3: changing `.ktesio/installed` or the `ktb` version invalidates and rebuilds `.ktesio/cache/records-<kind>`
- ac4: a corrupt, truncated, oversized, or symlinked cache file falls back cleanly without error, and a read-only cache folder still answers
- ac5: `recall <id>` uses the fast path without parsing unchanged records, returns identical `superseded` and `followed`, and `ops_counts.rs` caps match the lowered counts
- ac6: `built_on` bounds the adding-commit git walk with `--since=<created - 1 day>`, falls back to the unbounded walk when empty, and matches normal, backdated and uncommitted decisions
