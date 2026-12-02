+++
id = "int-8v3qtj"
kind = "intent"
title = "A story check leaves out a dated label that opens the requirement's paragraph"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A story criterion whose requirement follows a dated bold label in the same paragraph (`**AMENDED 2026-08-17 (reviewer gate, BLOCKER):** The writer …`) opened its check with the label; only a label standing alone was skipped (#173).

ac1: an `AC<n>` or requirement heading whose first paragraph opens with a bold label made of a capitalised word, an ISO date and anything up to the bold's end takes the text after the bold as its statement; a label with nothing after it gives way to the next paragraph.
ac2: a bold lead with no date, with a date after other words, with a word that is not capitalised, or with a bold inside it keeps its text; the source `acN` is kept, a check an older import wrote with the label keeps its number, and a second import finds nothing to change.
