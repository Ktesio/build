+++
id = "dec-gs7xm8"
kind = "decision"
title = "Story checks skip dated provenance notes and criteria the story withdraws"
created = "2026-12-01"
links = ["implements:int-hce2zd", "depends_on:dec-n1s1e1"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-story-check-text"
+++

A story's acceptance heading takes as its statement the first paragraph that does not open with a dated bold label: one word and an ISO date, `**ADDED 2026-08-17**` or `**Amended 2026-09-01:**`. Those say where a criterion came from, not what it requires; with no other paragraph the check is the heading alone. Requirement headings (`FR-1 …`) read their statement the same way. An `AC<n>` heading whose title the story withdraws gives no check: it opens with the word `Superseded` or `Withdrawn`, opens with a bracketed note holding superseded, withdrawn or kept for the record, or is struck through. Only the opening counts, so a title such as `Links to superseded records follow to the head` stays a check. List items and bold-labelled paragraphs are not filtered: their title and body cannot be told apart, and a body may mention superseded records as part of the requirement. Why: heronis.run's 8.12 ac8 held `ADDED 2026-08-17 by the accepted …` instead of its requirement, and 6.22's open story carried a `(superseded framing, kept for the record)` criterion as a live gate. Not chosen: tagging withdrawn criteria as historical checks, since a check is something to pass and the story body keeps the text.
