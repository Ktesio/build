+++
id = "dec-93k6fe"
kind = "decision"
title = "Failure lines first; the full output of a failed check goes to .ktesio/cache/logs"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/log.rs"]
tags = ["verify"]
subject = "verify-failure-log"
+++

Output up to 40 lines is shown whole. Longer output keeps runner, compiler and linter failure shapes (FAILED, panicked at, `error`, ✗, not ok) with two lines after each, then lines that only mention an error, then the last three; pass lines never count. What is left out is saved as `<task>.log`, named in `failure`, replaced on the next failure and dropped after a week. Why: with parallel tests the first 40 lines containing "error" hid the one failing test.
