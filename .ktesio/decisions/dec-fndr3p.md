+++
id = "dec-fndr3p"
kind = "decision"
title = "digest passes git a zoned raw timestamp"
created = "2026-11-29"
links = ["implements:int-513r4a"]
paths = ["crates/ktesio-verify/src/digest.rs"]
+++

`since_arg` gives git `--since=@N +0000`: with the zone, git reads `@N` as unix seconds at any length; without it, only above eight digits. `since <= 0` passes no `--since` at all, so 1970-01-01 and earlier mean all history.
