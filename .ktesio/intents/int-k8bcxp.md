+++
id = "int-k8bcxp"
kind = "intent"
title = "A takeover lists epics text its own record drops, and a hand-matched story's section edit reaches its epic"
created = "2026-12-02"
links = ["touches:int-rm0p4w"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

An epics-file story an intent written by hand stood for lost text without a word when its own file took that intent over: the takeover listed only the lines neither record held, and the hand-written intent had copied the whole section, so a `Depends on:` line with its ruling went into no live record unreported. Until a story gets its file, an edit to its section reached no record either. (#192)

ac1: when a story's file takes over the record its epics-file section or a hand-written intent gave it, `changes.text_dropped` lists each line of the section its own record does not hold, other than the old record's checks; prose only the old record held is listed.
ac2: a story a hand-written intent stands for has its section's digest in its epic's `source`; an edit to that section makes the epic `changed`, with `changes.section`, in `import` and in `check`, and the hand-written intent is left as it is.
ac3: an epic record written before that digest stays `same` and is not rewritten.
