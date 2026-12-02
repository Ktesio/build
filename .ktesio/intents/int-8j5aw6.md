+++
id = "int-8j5aw6"
kind = "intent"
title = "A story file takes over the intent written for its story; moved lines are no change"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A story known only from the epics document, and stood for by an intent written by hand, got a second live intent when its spec file was added: the import wrote the file's intent as new and left the hand-written one, which the epic kept linking. Checks that name their line (`(line N)`: an epics-file story's, a requirement's bullets, a part's `Full text:`) were restated whenever a line was added above them, and the reply did not say the added text went into no record. A restatement that kept the importer's `source` read as `same` from its hash alone, so a status it got wrong went unseen. (#148, #150, #157)

ac1: a story file whose story an intent written by hand stood for supersedes that intent, keeps its links and subject, and its epic links the file's intent instead.
ac2: a story file that takes over a record, written by hand or imported from its section, keeps that record's check numbers for the checks it still has and gives new checks numbers it never held.
ac3: a document whose lines moved and whose records differ only in their `(line N)` keeps those records the same, in `import` and in `check`.
ac4: the import reply names, in `lines_moved`, each document whose lines moved under records it kept.
ac5: the import reply names, in `state_drift`, each record it leaves `same` whose status tag is not the one its document gives, and rewrites nothing for it.
