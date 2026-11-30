+++
id = "dec-hq60d9"
kind = "decision"
title = "A re-import that differs only in the hash keeps the live record"
created = "2026-11-30"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["unattended", "import"]
+++

When the record a re-import would produce reads exactly as the live one at its location (kind, title, body, tags, links; a link to a record it supersedes or never creates is a difference; paths and ref carry over) and only the hash at the end of `source` differs, the item is `same`: no new record, and `check` reports no drift for it. Not chosen: a quiet hash refresh, since it would edit a record in place, and a separate count, since the outcome is identical. Why: epics kept up after their links were remapped came back as updates on every import.
