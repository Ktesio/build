+++
id = "int-xg0qss"
kind = "intent"
title = "check reads a deferred entry's title for its mark"
created = "2026-11-30"
paths = ["crates/ktesio-model/src/util.rs"]
tags = ["check"]
+++

An imported entry titled `Deferred: SUPERSEDED 2026-10-07 by spec-...` stayed open with no `check` warning: the `Deferred: ` prefix hid the opening word, and MOVED, HANDED TO and CHARTERED AS were not marks.
ac1: `title_given_up` reads a title after a `Deferred: ` prefix, and takes MOVED, HANDED TO or CHARTERED AS in capitals opening it, or after an arrow, as a mark the work went elsewhere.
ac2: no mark in `NOT CHARTERED`, `NOT DONE HERE`, `WRITTEN, NOT APPLIED` or a capital word after an open status (`OPEN (low) — A SUPERSEDED ...`).
ac3: an epics story headed with such a mark arrives as history on import, like other marks.
