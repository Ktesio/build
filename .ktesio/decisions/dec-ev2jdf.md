+++
id = "dec-ev2jdf"
kind = "decision"
title = "check finds changed source documents by running the importer's parsers"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
supersedes = ["dec-45rbev"]
paths = ["crates/ktesio-verify/src/check.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-model/src/drift.rs"]
tags = ["migrate"]
subject = "import-drift"
+++

`check` reads the documents again with the importer's own parsers (no model, nothing written) and compares each item's `source` with the live record at the same location: a different hash is a `source-changed` warning, one per document, naming its records and `ktb import --from <framework>`. It runs in both scopes, only when a live record carries an importer's tag (`bmad`, `speckit`, `constitution`, `adr`), and only for the frameworks whose records are there. `digest` lists the finding with its other drift lines. Not reported: a document or section that no longer exists (a repo may delete its old documents after migrating), a moved file, and a dropped document made live again; `ktb import` handles those. Why the importer and not a file hash or git dates: the hash in `source` is of the record's text, one per section, so only the importer can tell an edit to this record's section from an edit elsewhere in the file; a date check would keep warning after an import that found nothing to change. Cost, measured on a store of 1,558 records from about 1,300 documents: 40 to 90 ms on a 380 ms `check`. The importer lives in the `ktb` binary's crate, above `check`, so the binary registers it at start through `ktesio_model::set_source_drift`; the `check` tool call and the command share it, and with none registered `check` reports nothing. `sync` stays silent: it runs on every pack and has no findings to carry.
