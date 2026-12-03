+++
id = "dec-yr26bg"
kind = "decision"
title = "A story state a person restated survives re-import until its document says something new"
created = "2026-12-03"
links = ["implements:int-x4fk09", "depends_on:dec-72gsfv", "depends_on:dec-wtabcd"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/restate.rs"]
tags = ["import"]
subject = "import-status-conflicts"
+++

A story state a person restated on an imported intent survives re-import; the file's word still wins wherever nobody restated it (dec-72gsfv, dec-wtabcd stand). A live intent's state is a person's when it carries the tag `state-by-hand`, which `record --state` now writes on an intent that has a `source` and an import keeps, or when it supersedes a record at the same `source`, hash and all, with another status (a restatement from before the tag; the import never writes a record at the source it supersedes). While the document still gives the state it gave before that restatement (the status of the newest record up the line that neither mark covers), the import keeps the person's state: a `same` record stays, a rewrite carries the document's other changes with that status tag, its `Status:` lines and the mark. `tracker.conflicts` lists the document with `kept: "hand"`, the state and the ids (`kept: "file"` on the others); with no tracker, `state_drift` does with `kept: "hand"`; a document that gives no state is not listed. `check` keeps the state the same way, so it gives no `source-changed` for it. A new state in the document after the restatement is a new statement and wins: the record takes it and loses the mark. Restating to the file's state gives it back. A record matched at another place (a story's file taking over its epics section) takes the file's word. Why: heronis.run imports from an immutable archive (`--source-ref`), so stale story files can't be fixed, and each re-import reverted the restated states (#194). Not chosen: `--status-from tracker`, which makes the tracker win everywhere; a field in the record format, where a tag does.
