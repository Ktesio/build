+++
id = "int-ctxn13"
kind = "intent"
title = "A goal run signals only the agent groups listed, never every process"
created = "2026-12-12"
paths = ["crates/ktesio-hosts/src/exec.rs", "crates/ktesio-cli/src/cap.rs"]
tags = ["run"]
+++

A goal run lists the process groups of nested agents in `.ktesio/cache/<run>.pids`, inside the repo where an agent can write, and ktb signals each line as a group: at a session's end (KILL) and around a cap question (STOP, CONT). The cap path used lines as they were, so a line `1` sent `kill -s STOP -- -1` to every process of the user, and `0` reached ktb's own group.
- ac1: only a line holding a pid above 1 that fits a `pid_t` is signalled, never ktb's own pid or process group, nor its parent's; `0`, `1`, `-1`, words and out-of-range numbers are skipped, the same in the session-end kill and the cap's stop and continue.
