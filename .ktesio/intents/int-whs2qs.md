+++
id = "int-whs2qs"
kind = "intent"
title = "A follow-up fix line counts the decisions it brings along"
created = "2026-12-10"
links = ["depends_on:int-jvm7xw"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

A follow-up fix on a done task named only the doc it changed, "Follow-up fix in 0009-retire-bmad-for-ktesio-build.md: Pin ktb 0.0.29", though it also added a decision (#260). The line read as a doc-only fix. Decisions and other `.ktesio/` entries are left out of the one-or-two names on purpose, so one name of many is not given, but nothing then said they were there.
Out of scope: a follow-up of `.ktesio/` entries alone, which keeps `Record a decision: <title>`; the first round's message.
ac1: a follow-up that changes other files and `.ktesio/` entries counts the entries by kind after the file names, `Follow-up fix in adr-0009.md and a decision: <goal>`, with two files `in a.md, b.rs and 2 decisions`, with more files, or when the names would leave the goal too little room, `Follow-up fix and a decision: <goal>`
ac2: below the goal it lists each entry's id and title under `Records in this commit:`
ac3: a follow-up without `.ktesio/` entries reads as it did
