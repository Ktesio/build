+++
id = "dec-3b1bjt"
kind = "decision"
title = "A cut commit subject ends on a phrase; the goal opens the body; follow-ups say so"
created = "2026-11-29"
links = ["implements:int-5y8as8", "depends_on:dec-c7hxq1"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "commit-subject"
+++

A goal longer than 72 bytes is cut on the goal alone (the Conventional Commits type is added after, and takes its room): at the last clause break past a quarter of the room (`: `, `; `, ` - `, ` (`, a sentence end), else at a word, then words that only lead on (`for`, `the`, `and`) are dropped, and a last `preposition word` pair goes too, since the object most likely lost its end. No ellipsis: the full goal opens the commit body above the trailers, so nothing is lost and git still reads the trailers. A commit on a done task is `Follow-up fix in <files changed>: <goal>`, keeps the task's type, and is numbered when a recent subject is the same; it used to repeat the task's subject with the task's first planned file. Builds on dec-c7hxq1. Why: subjects ended mid-phrase ("... for ktb") and a review fix named a file it never touched.
