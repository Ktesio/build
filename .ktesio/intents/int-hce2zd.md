+++
id = "int-hce2zd"
kind = "intent"
title = "Import skips provenance notes and withdrawn criteria in story checks"
created = "2026-12-01"
links = ["depends_on:int-5n5848"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A BMAD story's `### AC1b — title` heading followed by `**ADDED 2026-08-17** by the accepted ...` gave a check holding that provenance line instead of the requirement after it. A heading the story marks `(superseded framing, kept for the record)` gave a live check that a builder of the open story would treat as a gate.
ac1: an acceptance or requirement heading's check takes its first paragraph that does not open with a dated bold label (`**ADDED 2026-08-17**`, `**Amended 2026-09-01:**`); with no other paragraph it is the heading alone.
ac2: an `AC<n>` heading whose title opens with `Superseded` or `Withdrawn`, opens with a bracketed note saying superseded, withdrawn or kept for the record, or is struck through, gives no check; a title that mentions superseded records later on is a check as before.
ac3: re-importing a story imported before this change keeps the number of a lettered check whose text drops its provenance line, and lists a withdrawn criterion's check as dropped.
