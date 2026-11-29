+++
id = "dec-pzx8yv"
kind = "decision"
title = "[verify] env, detach and detect shape how checks run"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/run.rs", "crates/ktesio-model/src/config.rs"]
tags = ["verify"]
subject = "verify-environment"
+++

`env` adds variables to every check. `detach = false` drops the private process group and gives a check the terminal as stdin when ktb has one, never ktb's own stdin (under MCP that is the protocol); a timeout then ends only the check's shell. `detect = false` runs no detected commands, for repos whose task checks already cover them. Why: a check that passed in the shell failed detached, and detected npm scripts repeated lanes a task check had run.
