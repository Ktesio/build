+++
id = "int-whs2qs"
kind = "intent"
title = "A follow-up commit names the records it holds with its files"
created = "2026-12-10"
links = ["depends_on:int-jvm7xw"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

A follow-up commit on a done task named only the doc it changed, "Follow-up fix in 0009-retire-bmad-for-ktesio-build.md: Pin ktb 0.0.29", though it also added a decision record (#260). Its subject read as a doc-only fix. Records were left out of the file count on purpose, so one name of many is not given, but nothing then said they were there.
Out of scope: a follow-up of records alone, which keeps its `Record a decision: <title>` subject; a task's first commit.
ac1: a follow-up that changes other files and records names the records in its subject after the files, `Follow-up fix in adr-0009.md and a decision: <goal>`, with two files `in a.md, b.rs and 2 decisions`, and with more files `Follow-up fix and a decision: <goal>`
ac2: its body lists each record's id and title after the task's goal, under `With a decision:`
ac3: a follow-up without records keeps the subject and body it had
