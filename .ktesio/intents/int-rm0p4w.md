+++
id = "int-rm0p4w"
kind = "intent"
title = "Epics-file text a story's file leaves out is listed, and long ledger entries keep their dated status lines"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A story that gains its own file stops being read from its epics-file section: amendments written only there (a moved dependency, a GO edge) went into no record without a word, and a later edit to that section left its story and epic `same`. A ledger entry longer than 1,800 bytes kept its first 1,200 and last 500 bytes, so dated status lines written in its middle were lost from the record. (#168, #149)

ac1: when a story's file takes over the record its epics-file section or a hand-written intent gave it, the dry run's `changes.text_dropped` lists each line of that section that neither record holds.
ac2: a story read from its own file carries a digest of its epics-file section in its `source`; an edit to that section makes the story's intent and its epic `changed`, with `changes.section` naming the section, in `import` and in `check`.
ac3: a story record written before section digests stays `same` and is not rewritten.
ac4: a ledger entry over 1,800 bytes keeps, besides its head and tail, every dated status line between them (a capitalised word and an ISO date opening a line or sentence), up to 4,000 bytes of them, the latest that fit; its hash still reads the whole entry.
