+++
id = "int-gn0txh"
kind = "intent"
title = "A stale finding names the command that answers it"
created = "2026-12-09"
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

An agent reading `check` or `digest` output without the ktb-check skill could not tell how to answer a stale finding that still holds, although a command exists for it (#238). The finding now names the command.
Out of scope: what confirm does, or which records go stale.
ac1: a `stale` finding's message ends with `If so: ktb check --confirm <id>`, naming that record's id, in `check` JSON and in `digest` drift.
