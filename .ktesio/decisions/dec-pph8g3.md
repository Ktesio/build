+++
id = "dec-pph8g3"
kind = "decision"
title = "Progress is derived from committed data; an intent's status tag is its source's word"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d", "depends_on:dec-n8bmb7"]
supersedes = ["dec-td2j27", "asm-62gpa1"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-model/src/scan.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/restate.rs"]
tags = ["status", "migrate"]
subject = "progress"
+++

Intent state still comes from committed data only, never from local state: its acN lines, tests citing `<intent-id>#acN`, and `Ktesio-Intent:` and `Ktesio-Checks:` trailers (one `git log` from the oldest intent's date, citations from the cached `git grep`, as before), and now the intent's own tag. `status-done` makes it done, `status-on-hold` makes it held (never `next`, nor is what waits on it; not stuck, not done) and `status-in-progress` makes it doing; other status tags are not read. Import writes the tags from the tracker (hold, blocked, paused and parked become `status-on-hold`), and `ktb record intent --supersedes ID --state S` restates an intent with another one. A `depends_on` link to a superseded intent follows to the intent that superseded it, so a goal keeps a restated part. Why: work built before a migration has no citations or trailers, so 316 shipped stories read as todo and `next` named held and finished work; and a hold is a person's call that no code shows. The tag is a claim, not proof. It lives in a committed record, so every clone still agrees, but it can drift from the code as any record can: so it only ever adds done or held, and derived evidence still counts the rest. Not chosen: a state field (a file format change for what the tag already carries, asm-62gpa1); counting `status-done` on imported records only (a record restated by hand has no sure mark of import); a separate record that holds an intent (a second mechanism beside the tag import already writes). Revisit if tagged-done intents start to hide unbuilt work: `check` could then compare the tag with the citations.
