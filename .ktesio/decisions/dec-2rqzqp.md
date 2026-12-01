+++
id = "dec-2rqzqp"
kind = "decision"
title = "A docs or chore task's floor comes from guard risk alone; unindexed named files are sized from disk"
created = "2026-12-01"
links = ["implements:int-ebyr4z"]
paths = ["crates/ktesio-guard/src/route.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["guard"]
+++

Two changes to `plan`'s routing signals, both from a chore planned over files the index didn't hold.

- Size: a named file the index doesn't hold (new, untracked, under `.ktesio/`) counts its lines from the working tree, so the size reason no longer reads `0 lines` for files with text in them. A reason with no lines at all leaves the count out. The count stays the whole file, as for indexed files, not the diff.
- Floor: a task the plan or triage calls `docs` or `chore` takes its floor from `[guard] risk` in ktesio.toml only; a kind guessed from the goal's words keeps the record floor. The kind is the planner's word, as for the score: a repo that wants a hard floor writes it in `[guard] risk`. Record tags still show in the task's `tags` and still drive review lenses, and `why` names the ones that left the floor alone. Every other kind keeps the floor from record tags.

Not chosen: a rule by file type (the pin file in the report was covered by a decision tagged `migration`, so only the task kind separates the case), weighting tags by how many records share a path, or a done-in-place task flag (a separate feature).
