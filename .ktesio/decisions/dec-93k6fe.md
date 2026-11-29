+++
id = "dec-93k6fe"
kind = "decision"
title = "Failure lines lead; the whole output is saved to a log"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/log.rs"]
tags = ["verify"]
subject = "verify-failure-log"
+++

Output up to 40 lines is shown whole. Longer output keeps failure shapes from runners, compilers and linters with two lines below each, then lines that only mention an error, then the last three; passing lines never count. The whole output is saved as `.ktesio/cache/logs/<id>.log`, named in `failure`, and dropped after a week. Why: with parallel tests the first 40 lines containing "error" hid the failing one.
