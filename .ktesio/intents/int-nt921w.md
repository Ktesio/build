+++
id = "int-nt921w"
kind = "intent"
title = "Import takes a story file's checks from its acceptance criteria only, numbered once across parts"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A long BMAD story file came back with notes, task lines, review findings and sentence fragments as its checks: 25 for a story with 4 acceptance criteria, 23 for one with 6. The parts it split into numbered their checks from ac1 each, so `ac4` was in three of them.
ac1: a story file's checks come only from its acceptance criteria: a section headed `Acceptance Criteria` (alone or with a note after a dash, colon, comma or bracket) or `Acceptance`, the `AC<n>` sub-headings under it, and `**Acceptance Criteria:**` blocks. A `Tasks & Acceptance` section, task lists, dev notes and review findings give none.
ac2: `AC4's ...` and `AC1 is ...` (an id followed by a verb such as is, has, must or wants) are text, not `AC<n>` ids, in every document; `AC2 shows ...` is still an id.
ac3: when a document's checks are split into parts, the parts number them as one list: a check without a source number takes the next free number across every part, so no two parts hold the same `acN`.
ac4: a re-import dry run marks a rewrite whose checks differ only in their numbers with `numbers`, shown as `check numbers`.
ac5: a story file with no such acceptance section or block keeps its checks as before.
ac6: a rewrite supersedes the part intents its old record depended on that the document no longer has, and lists them in `retires`; a part another record depends on is kept and listed in `stale`.
