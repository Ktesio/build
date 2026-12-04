+++
id = "int-k4kfz9"
kind = "intent"
title = "One import settles what its dry run reports"
created = "2026-12-03"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

One import did not settle what its dry run reported: a dry run after it still named records `changed`, and a second import was needed (#200). Two branches that each re-imported a document left two live records at its place; the import rewrote one, and the next run read the other. A deferral linked a document whose record a hand restatement (a `ref`, no `source`) had superseded, and the link named the superseded record.

ac1: where two or more live imported records share a source place, one import leaves one: its rewrite supersedes the others, and the dry run lists them under `retires`; the next dry run is all `same`, and `check` reports the place until then.
ac2: a link an import writes names the live head of the record at the linked place, following `supersedes`, as the dry run compares it.
ac3: records are written after the records they link to; a link no record can answer is listed in the reply's `unlinked`, the same in a dry run.
