+++
id = "dec-depwmx"
kind = "decision"
title = "A story's file takes over the intent written for it; moved lines are no change"
created = "2026-12-02"
links = ["implements:int-8j5aw6", "depends_on:dec-n1s1e1", "depends_on:dec-nga41h"]
supersedes = ["dec-tt4tnh"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-story-match"
+++

An epics-file story with no file of its own and no live imported record is left to the one live intent without a source that stands for it, by its number and a title word or by its `ref` (another number, a `ref` to another file, two candidates or a number another epics file writes rule it out); the reply lists it in `matched` and the epic depends on it. When the story's one file appears with no record yet, its intent supersedes that intent (unless dropped), as it does the section's record, and keeps its links and subject; either way it numbers its checks against the record it takes over, as a rewrite does. A rewrite whose body differs from the live record only in `(line N)` is `same` in `import` and `check`, and the reply's `lines_moved` names the document. A record left `same` whose status tag is not the document's is named in `state_drift`, not rewritten, since a person may have restated it on purpose (a tracker behind its merges). Why: a story's file left two live intents for one story, and a note above a story's criteria restated it only to renumber its lines. Not chosen: carrying such notes into records; an intent holds a summary and checks and names its document.
