+++
id = "int-arhy45"
kind = "intent"
title = "Concurrent ktb starts share a new cache"
created = "2026-11-29"
paths = ["crates/ktesio-store/src/lib.rs"]
+++

Two `ktb` processes that open a new cache together both start: neither fails with "database is locked".

- ac1: a goal run started while `ktb run --answer probe` runs every 100 ms neither fails nor makes a probe fail with "database is locked".
