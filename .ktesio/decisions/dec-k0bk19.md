+++
id = "dec-k0bk19"
kind = "decision"
title = "A test red by design is a warn control, named in the commit"
created = "2026-12-02"
links = ["depends_on:dec-4zgv34", "implements:int-ph5ytn"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

A test red by design until an operator step is accepted the way the repo already records a check that may fail: leave it out of the `[verify] commands` lane and run it as a `control` with severity `warn`, whose body says what it waits for. Repo commands still block, as dec-4zgv34 holds. A failed warn control is listed in `flags` and named in the commit, task or merge, as `Ktesio-Warn: <control id>`, so the acceptance is in history. When the step is done, supersede the control with severity `error`. Lanes a script chains with `&&` are listed as separate `[verify] commands` entries, so `ran` names the one that failed and the lanes that passed are cached on the next run. Not chosen: `--accept-failing <test>` on verify (a per-run excuse no record holds, and MCP schema tokens); an xfail lesson read by verify (a second kind of excuse beside controls).
