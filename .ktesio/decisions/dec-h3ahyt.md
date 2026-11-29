+++
id = "dec-h3ahyt"
kind = "decision"
title = "Superseding carries source, ref and paths forward"
created = "2026-11-29"
paths = ["crates/ktesio-model/src/ops.rs"]
tags = ["records"]
subject = "record-carry"
+++

`record` with `supersedes` copies `source`, `ref` and `paths` from what it replaces, same kind only, each when the call leaves it empty: `paths` merged, `source` and `ref` when there is one value, and `source` only while nothing else live has it, because import keeps one per source location. `--fresh` turns it off; nothing else is copied. Why: a replacement lost its `source`, so import and lookups by source saw only what was superseded. The hash stays, so a re-import skips the replacement until the document changes.
