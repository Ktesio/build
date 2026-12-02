+++
id = "int-m6dzpw"
kind = "intent"
title = "Deferred entries link their spec, split grouped items and keep status lines after a blank line"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

Deferred-work entries were not linked to the spec or story they came from (#175); an entry grouping several items was one intent that a status line about one item closed whole (#176); and a status line after a blank line was dropped without a word (#177).

ac1: an entry links, as `touches`, the spec, story or PRD intent its `source_spec:` names by path, else the one document its section heading names by file name or story number; two candidates, or a `source_spec:` naming no imported document, link none.
ac2: an entry with two or more `summary:` lines, or a list entry that is a bold label alone over nested bullets, is one intent per item with its own status; the first keeps the entry's key, and one summary or nested bullets under a sentence stay one intent.
ac3: an indented paragraph under a list entry, and a paragraph at the margin opening with a status word and an ISO date, belong to the entry before them across blank lines; such a line before a section's first entry is listed in `orphans`.
ac4: a second import finds every record `same`.
