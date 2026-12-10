+++
id = "dec-22d4qc"
kind = "decision"
title = "A follow-up fix line counts decisions after the file names"
created = "2026-12-10"
links = ["depends_on:dec-6kf3em", "implements:int-whs2qs"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "follow-up-subject"
+++

Builds on dec-6kf3em. A follow-up fix that brings `.ktesio/` entries along with other files counts them by kind after the file names, `Follow-up fix in adr-0009.md and a decision: <goal>`; two names take a comma, `in a.md, b.rs and 2 decisions`; with more files, or when names and count would leave the goal under its least room, the entries alone are counted, `Follow-up fix and a decision: <goal>`. Below the goal, `Records in this commit:` lists each one's id and title, added or edited alike; a deleted entry is not counted. Entries still don't count towards the one-or-two names: an entry's path says nothing its title doesn't. Not chosen: titles in the first line, which would crowd out the goal; leaving them unsaid, which read as a doc-only fix (#260). A follow-up of entries alone keeps `Record a decision: <title>`.
