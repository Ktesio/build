+++
id = "dec-pgkqqf"
kind = "decision"
title = "A look at the work tree counts as run time, and no answer settles nothing"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "depends_on:dec-87gedg"]
paths = ["crates/ktesio-hosts/src/exec.rs", "crates/ktesio-model/src/git.rs"]
tags = ["run"]
+++

While an attempt runs, ktb runs `git status` every 10 s to see whether a file changed (`stall_s`). One that took over 5 s, behind a slow `core.fsmonitor` hook, read as a suspended laptop and was left out of `timeout_s`, so a hook that hung switched off every limit of the run.

Now the look counts as the attempt's time. It is stopped after the time between two looks (30 s for the one before the agent starts and the one after it failed). What a look takes past its limit and 5 s more is still read as a suspended ktb.

A look with no answer settles nothing: the agent is not called stuck, and `timeout_s` ends it. Not chosen: reading it as "no change", which would stop an agent that is working only because git is slow; looking from another thread, which the loop does not need once a look is bounded. Killing this git never removes an `index.lock`: it takes none, so one found then belongs to the agent's git.
