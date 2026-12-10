+++
id = "dec-22d4qc"
kind = "decision"
title = "A follow-up counts the records it holds after its files"
created = "2026-12-10"
links = ["depends_on:dec-6kf3em", "implements:int-whs2qs"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "follow-up-subject"
+++

Builds on dec-6kf3em. A follow-up that holds records and other files counts the records after the files in its subject, `Follow-up fix in adr-0009.md and a decision: <goal>`; two file names take a comma, `in a.md, b.rs and 2 decisions`; with more files the records alone are counted, `Follow-up fix and a decision: <goal>`. The body lists each record's id and title under `With a decision:` after the task's goal. Records still don't count towards the one-or-two file names: a record path says nothing a title doesn't. Not chosen: naming a record by its title in the subject, which would crowd out the goal the subject is about; leaving records out, which read as a doc-only fix (#260). A follow-up of records alone keeps `Record a decision: <title>`.
