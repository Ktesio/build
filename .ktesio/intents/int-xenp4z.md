+++
id = "int-xenp4z"
kind = "intent"
title = "check names records whose ref document changed after them"
created = "2026-12-01"
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

A record written by hand from a document named in its `ref` is flagged when that document changes after it, as an imported record is by `source-changed`.
ac1: a record whose `ref` names a repo file gets a `ref-changed` warning, one per file, when the file differs from its text in the commit that added the record; by default only for files changed since `HEAD`, with `--all` for every one
ac2: an `@Heading` in the `ref`, or else the one heading that reads as the record's title, narrows the comparison to that section, so an edit elsewhere in the file is no finding for it
ac3: tracker references, files that do not exist, records not committed, imported records, `history` records and done intents get none
ac4: a record that supersedes a flagged one and is committed after the change clears it
