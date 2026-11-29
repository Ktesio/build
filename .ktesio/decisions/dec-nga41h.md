+++
id = "dec-nga41h"
kind = "decision"
title = "An epic depends on the stories its epics file writes, a story file standing in for its section"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-epics"
+++

An epics file's `## Epic N:` intent is written after the story files are read and depends on every `### Story N.M:` inside it. A story whose number names a story file (`1-2-x`, `story-1.2`, `1.2.story`) or a quick-flow spec (`spec-N-M-...`) is that file's intent (of several, the ones named after the story's tracker key, so a review is not taken for the story); such a file written later takes over the section's record and its parts, or revives a dropped section, and one with no status of its own takes the tracker's, which then joins its hash. A file that drops its story is not waited on. Any other story becomes an intent from its section, tagged `story`, with the status of the tracker key its number and title slug find, and checks from its acceptance block (else its own text before any sub-heading) in the form they are written in: one per `**Given**` block, else one per bullet, else one per paragraph, each with its line; past 6 KB they go to parts. A dropped story gets its own history decision, which a revival of the story supersedes. The set of stories joins the epic's hash, so adding one re-records the epic. Why: stories planned in epics.md but never given a file were lost, and epics had no checks of their own to show progress.
