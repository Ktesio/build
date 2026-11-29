+++
id = "dec-93k6fe"
kind = "decision"
title = "A failure leads with its failing lines; all of it is kept in a file"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/log.rs"]
tags = ["verify"]
subject = "verify-failure-log"
+++

Up to 40 lines are given whole. Past that, lines shaped like a failure lead, each with the two lines below it, then lines that only name one, then the last three; passing lines never qualify. All of it is written to a `<id>.log` file in the ignored part of `.ktesio/`, which `failure` names, and is dropped a week later. Why: in a parallel suite the first 40 lines containing "error" hid the failing one.
