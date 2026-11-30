+++
id = "dec-bjw5mv"
kind = "decision"
title = "A story file's checks are its acceptance criteria, numbered once across parts"
created = "2026-11-30"
links = ["implements:int-nt921w", "depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-story-checks"
+++

A BMAD story file's checks are its acceptance criteria: a heading `Acceptance Criteria` (alone or with a note after a dash, colon, comma or bracket) or `Acceptance`, the `AC<n>` and requirement headings under it, and `**Acceptance Criteria:**` blocks; a story file with none of these reads as any spec does. Task lists are not checks, with or without subtasks: they say how, the criteria say what is accepted, and BMAD tasks already name the AC they serve. `AC4's` and an id followed by a verb (`AC1 is`, `AC5 wants`) are prose, not ids, in every document. A split document numbers its checks once, so each `acN` names one part; a rewrite supersedes the parts its document no longer has (`retires`) unless another record depends on one, and one whose checks only moved number says `numbers`. Why: notes, tasks and fragments under `Tasks & Acceptance` and `AC4's ...` headings came in as checks, and three parts of one story each held `ac4`. Not chosen: tasks as checks, since BMAD's template keeps them under `Tasks / Subtasks`, which never gave checks, and counting them would rewrite every imported story.
