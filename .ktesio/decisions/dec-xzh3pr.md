+++
id = "dec-xzh3pr"
kind = "decision"
title = "A superseding record inherits source, ref and paths; one live record per source"
created = "2026-11-29"
supersedes = ["dec-3k534q"]
paths = ["crates/ktesio-model/src/ops.rs"]
tags = ["records"]
subject = "record-carry"
+++

`record` with `supersedes` copies `source`, `ref` and `paths` from the superseded records of the same kind, for each field the call leaves empty: `paths` are merged in the order given; `source` and `ref` carry only when those records hold one value between them, and `source` only while no other live record of the kind has it, so a split leaves one record answering for the document. `fresh` (`--fresh`) turns it off. Other kinds are not read: an intent's source does not move onto the decision that drops it. Title, body, tags, links and subject are never copied. Why: a replacement written by hand lost its `source`, so import and scripts that look a document up by source saw only the superseded record; the hash stays, so a re-import skips the replacement until the file changes, then supersedes it. Import keeps one record per source location, so two live records with one source would leave the second stale for good (found in review). A recall query by source was not added: the field on the live record answers it without a new argument in the tool schema.
