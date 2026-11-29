+++
id = "int-w5cx5a"
kind = "intent"
title = "An epics file's stories are intents their epic depends on"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

Import made each `## Epic N:` section of an epics file an intent and left its `### Story N.M:` sections to story files, so a story with no file of its own was never imported and its epic had nothing to wait on (103 stories in one repo).
ac1: an epic depends on each story written inside it.
ac2: a story with no file of its own becomes an intent with checks from its acceptance block, else its own text before any sub-heading, in the form they are written in: one per `**Given**` block, else one per top-level or numbered bullet with its sub-bullets, else one per paragraph, each with its line; a story past 6 KB is split into parts.
ac3: a story with a file of its own (`1-2-x`, `story-1.2`, `1.2.story` or a quick-flow `spec-N-M-...`) is that file's intent, not a second one, and its tracker key counts as matched; a file written after the section was imported supersedes the section's record.
ac4: a story takes the `status-*` tag of the tracker key its number and title find.
ac5: a dropped story arrives superseded by a history decision, its epic does not depend on it, and when it is live again its record supersedes that decision.
ac6: a second import of the same files finds nothing to change.
