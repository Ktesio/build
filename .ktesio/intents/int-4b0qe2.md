+++
id = "int-4b0qe2"
kind = "intent"
title = "check says when an imported record's document has changed"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/check.rs", "crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

An imported record kept the text of its document as it was on the day of the import. When the document changed later, `recall` served the old text and `ktb check` said nothing, although every record's `source` carries a hash of what was imported.
ac1: `ktb check` warns (`source-changed`) about each document whose imported records no longer match it, naming the records and the `ktb import` command that supersedes them.
ac2: the `check` tool call gives the same finding.
ac3: after that import, or with nothing changed, there is no finding; a document that is gone gives none.
ac4: one finding per document, however many records came from it.
