+++
id = "dec-ttcctf"
kind = "decision"
title = "A dated label that opens a criterion's requirement paragraph is left out of the check"
created = "2026-12-02"
links = ["implements:int-8v3qtj", "depends_on:dec-gs7xm8"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-story-check-text"
+++

An `AC<n>` or requirement heading whose first paragraph opens with a bold label made of a capitalised word of three letters or more, an ISO date and anything up to the bold's end (`**AMENDED 2026-08-17 (reviewer gate, BLOCKER):** The writer …`, `**DECIDED 2026-08-18 (owner, D-8).** …`) takes the text after the bold as its statement; a label with nothing after it gives way to the next paragraph. This extends dec-gs7xm8, which skipped such a label only when it stood alone as a word and a date. A bold lead with no date, with the date after other words, opening with a word that is not capitalised, or holding a bold of its own keeps its text. PRDs and epics read their requirement headings alike. A check an older import wrote with the label keeps its number: the prior record's check is also matched without the label, taken to end at its first `: ` or `. `. Why: heronis.run's 8.12 checks opened with `AMENDED 2026-08-17 (…)` and `ADDED 2026-08-18 (…). AMENDED later the same day.` instead of their requirement (#173). Not chosen: keeping the label as a note at the end of the check, since a check is what must hold and the story keeps the label; and stripping labels from list items, whose label and body dec-gs7xm8 does not tell apart.
