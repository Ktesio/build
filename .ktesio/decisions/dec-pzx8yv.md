+++
id = "dec-pzx8yv"
kind = "decision"
title = "[verify] env, detach and detect settings"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-verify/src/run.rs", "crates/ktesio-model/src/config.rs"]
tags = ["verify"]
subject = "verify-environment"
+++

`env` adds variables to every check. With `detach` off a check keeps ktb's process group and takes the terminal as stdin, never ktb's own (MCP speaks over it); a timeout then ends only the check's shell. With `detect` off the auto-found commands are skipped. Why: a check that passed in the shell failed detached, and npm scripts repeated lanes that had already passed.
