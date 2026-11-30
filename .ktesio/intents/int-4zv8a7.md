+++
id = "int-4zv8a7"
kind = "intent"
title = "A story an epics file marks not pursued arrives as history"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

An epics file's story headed `### Story 9.4 — NOT PURSUED (Option A chosen): ...` came in as an open intent with no `status-*` tag, so `status` offered it as work.
ac1: a story section whose heading marks it given up (`not pursued` opening its title, `NOT PURSUED` anywhere, `DROPPED` or another status word in capitals opening or ending its title, or a bracket holding only a status, `(dropped)`, `[superseded by 9.5]`) arrives tagged `status-dropped` and superseded by its own history decision, and its epic does not depend on it.
ac2: so does a story section whose text before any sub-heading has a `Status:`, `Resolution:` or `Resolved` line naming such a status.
ac3: a status word inside a title or bracket (`Cancel an order`, `(Deprecated API support)`, `leads not pursued by sales`), a line that only starts with one (`Status: Cancelled is shown`), a sub-section's line or a fenced line is no mark.
ac4: the story's own mark wins over its tracker key, and a second import of the same file finds nothing to change.
