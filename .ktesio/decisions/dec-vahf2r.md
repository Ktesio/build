+++
id = "dec-vahf2r"
kind = "decision"
title = "A failure leads with its failing lines; the capped output is kept in a file"
created = "2026-12-13"
links = ["implements:int-e4tm0h", "depends_on:dec-2h08wz"]
supersedes = ["dec-93k6fe"]
paths = ["crates/ktesio-verify/src/log.rs"]
tags = ["verify"]
subject = "verify-failure-log"
+++

Up to 40 lines are given whole. Past that, lines shaped like a failure lead, each with the two lines below it, then lines that only name one, then the last three; passing lines never qualify. The output `run_cmd` kept (the first 1 MiB and the last 4 MiB, joined by a `[ktb: N bytes of output left out]` line, dec-2h08wz) is written to a `<id>.log` file in the ignored part of `.ktesio/`, which `failure` names, and is dropped a week later; output under 5 MiB is saved whole, as int-e4tm0h ac2 asks. Why: in a parallel suite the first 40 lines containing "error" hid the failing one, and a check printing hundreds of megabytes drove ktb's memory to gigabytes.
