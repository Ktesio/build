+++
id = "int-3j34px"
kind = "intent"
title = "Import reads a resolved: line as a closed ledger entry"
created = "2026-12-03"
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-model/src/util.rs"]
tags = ["import"]
+++

A deferred-work ledger that marks a fixed entry with a trailing `resolved: <what landed> <date>` line, and keeps it listed, imported every such entry as open: only a capital `RESOLVED`, `CLOSED` or `LANDED` closed one. (#201)

ac1: an entry with a line opening `resolved:` in any case (after a list marker or emphasis), with what landed and an ISO date on it or the lines carrying it on, imports as done; so does a line opening `Resolved` and a date.
ac2: a `resolved:` line whose own sentence keeps part of the entry open, one with no date, only a date, a date to come or a date inside a path, one that says it has not landed (`not yet`, `once`), a longer label such as `resolved-in-part:`, and `resolved:` inside a sentence leave the entry open.
ac3: in an entry split into items, a `resolved:` line closes only the item it sits under; one after a blank line closes the last item.
