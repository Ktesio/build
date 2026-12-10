+++
id = "int-jvm7xw"
kind = "intent"
title = "Commit subjects close what they open, and a follow-up says what it holds"
created = "2026-12-10"
links = ["depends_on:int-5y8as8"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

verify's commit messages still misread in two ways (#249). A goal cut for the subject could end inside a backtick span it opened, leaving a stray backtick and bracket. A commit after the slice was done took its subject and body from round 1's goal, which said nothing of a review fix or of two new records, and named one file of 34 as `<file> and 33 more`.
ac1: a goal cut for the subject never ends inside a backtick span, bracket or double quote it opened: the cut ends before it, or, when that leaves under a quarter of the room, the mark that opened it is dropped
ac2: a follow-up's body says the id it follows was done before it, and gives round 1's goal as that id's, not as what changed
ac3: a follow-up subject names the files it changed only when one or two did; with more it names none
ac4: a follow-up of records alone takes its subject from their titles, `Record a decision: <title>` or `docs(records): <title>` in a Conventional Commits log, lists each record's id and title in the body, holds none of the goal and claims no checks
