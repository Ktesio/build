+++
id = "int-mevyk9"
kind = "intent"
title = "A repo-wide check that fails after the task's check passed says why, and how to commit"
created = "2026-12-01"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["verify"]
+++

After a task's own check passed, a repo-wide check that failed on a full disk or on load-sensitive tests outside the task left the work uncommitted, with no word on which tests failed or how to commit it.
ac1: a check whose output shows a full disk, an I/O error or a process the system killed is marked `infra` in `ran`, and verify answers `stop` with the remedy instead of a retry.
ac2: each `ran` entry says `why` it ran: the task's check, `[verify] commands`, a rule, a coverage floor, a control, or found in the build files (with the Cargo crates scope).
ac3: a failed check lists the tests its output names as failing (cargo, go, pytest) in `failed`, and the failure names them.
ac4: with `--commit`, when a repo-wide check fails after the task's own check passed, or fails on the machine, the failure says passed checks are cached and gives the commit message, trailers included, to commit the work by hand; a failing task check or control gets no such path.
