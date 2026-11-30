+++
id = "dec-t1cq2b"
kind = "decision"
title = "Intents an old import cut short get their own check warning"
created = "2026-11-30"
links = ["implements:int-gk52f9"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

`check` gives a `cut-checks` warning, its own kind, for a live intent imported from `<path>` with a `(N more in <path>)` line right after an `acN:` line, the shape imports before 0.0.5 wrote; a dropped one has its `dropped` warning instead. Not `source-changed`: that one needs the document where it was, and a cut record often outlives it. A finding, not a migration: only a re-import can read the lost checks.
