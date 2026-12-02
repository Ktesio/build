+++
id = "int-sgempv"
kind = "intent"
title = "source-changed tells a document edit from a new reading"
created = "2026-12-01"
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check", "migrate"]
+++

A `source-changed` finding says why the record no longer matches: an edit to the document, or a ktb that reads the same document differently.
ac1: a document that git shows unchanged since the commit that added its records is named unchanged, with the ktb version that reads it differently
ac2: a document edited after that commit, committed or not, is named changed since the import
ac3: when git cannot tell (records or document not committed), the wording is as before
ac4: the finding keeps its kind, severity and record, and import writes `source` as before, so an upgrade rewrites nothing
