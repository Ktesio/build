+++
id = "int-4t427x"
kind = "intent"
title = "Import names a story whose own status and tracker row disagree"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A story file's own status keeps winning over its tracker row, but when the two name different states the reply says so, so a stale one is fixed by hand (#172).

ac1: a BMAD story or spec whose own status (front matter or `Status:` line) and tracker row name different states is listed in `tracker.conflicts` with its file, its own status and the tracker's, and a terminal prints one line naming each.
ac2: the record still takes the file's own status; files whose two words name the same state, or that have only one of them, are not listed.
