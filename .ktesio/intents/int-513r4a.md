+++
id = "int-513r4a"
kind = "intent"
title = "digest --since keeps early times"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/digest.rs"]
+++

`ktb digest --since` with an early time lists everything built since then.

- ac1: `--since` 0, 100, 99999999, 946684800 or 1970-01-01 lists all eleven built changes of a test repo.
- ac2: a later `--since`, as a date or in seconds, still leaves out what came before it.
