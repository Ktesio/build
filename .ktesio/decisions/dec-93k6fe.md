+++
id = "dec-93k6fe"
kind = "decision"
title = "Failure lines lead; a failed check's whole output is saved under .ktesio/cache/logs"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/log.rs"]
tags = ["verify"]
subject = "verify-failure-log"
+++

Output up to 40 lines is shown whole. Longer output keeps runner, compiler and linter failure shapes (FAILED, panicked at, `error`, ✗, not ok) plus two lines below every hit, then lines that only mention an error, then the last three; lines reporting success never count. The rest is saved as `<id>.log`, named in `failure`, replaced on the next failure and dropped once a week old. Why: with parallel tests the first 40 lines containing "error" hid the one failing test.
