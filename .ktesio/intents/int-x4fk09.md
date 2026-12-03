+++
id = "int-x4fk09"
kind = "intent"
title = "A story state set by hand survives a re-import"
created = "2026-12-03"
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/restate.rs"]
tags = ["import"]
+++

A state a person set by hand on an imported intent survives every re-import, even when its story file sits in an archive nobody can edit (#194). The file still wins everywhere nobody corrected the state.

ac1: `ktb record intent --supersedes ID --state S` on an intent that has a `source` tags the new record `state-by-hand`; on an intent with no `source` it adds no tag.
ac2: a re-import whose document still gives the state it gave before the hand restatement keeps the hand state: a record left `same` is not rewritten, and a rewritten one (its document's text changed) carries the document's other changes with the hand status tag, its status lines set to that state and the `state-by-hand` tag.
ac3: a restatement made before the tag (same `source`, hash and all, as the record it supersedes, another status) counts as set by hand too.
ac4: each such document is listed in `tracker.conflicts` with `kept: "hand"`, the hand state and the record ids, beside its own word and the tracker's; a conflict where the file's word is imported says `kept: "file"`; with no tracker read, the record is listed in `state_drift` with `kept: "hand"`; a terminal prints one line for them.
ac5: when the document's state changes after the hand restatement (a new status word in the file or tracker row), the document's new state is imported and the `state-by-hand` tag goes; when the document comes to agree with the hand state, nothing is listed.
ac6: a second dry run after the import is all `same`.
