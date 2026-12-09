+++
id = "dec-6bg3q3"
kind = "decision"
title = "A record written by hand settles the imported records it supersedes"
created = "2026-12-09"
links = ["implements:int-jpqzwx", "depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

Only a `history` record with a `source` (the importer's own `Dropped:` record) marks what it supersedes as dropped, so a later import can bring that document back. A record written by hand that supersedes imported records settles them, parts included: their places come back `same`, whatever its tags. A settled document's intent gets no new parts on a re-import either (unless a live intent written by hand takes them), and no `Dropped:` record when everything it would replace is settled already. A document settled by hand stays so when it reads live again. An epic's new stories are still written, and an intent restated by hand that is still pursued (not done) is not settled: a `Dropped:` record still supersedes it.

Why: a hand decision tagged `history` read as an importer drop, so seven unchanged principles came back `changed` with nothing to show, and a spec kept as the past came back as six new intents and a new `Dropped:` record (Ktesio/build#235).
