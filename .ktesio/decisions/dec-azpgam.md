+++
id = "dec-azpgam"
kind = "decision"
title = "One ktb run per checkout; a re-plan mid-run removes tasks"
created = "2026-12-13"
links = ["implements:int-xnc5a1", "depends_on:dec-wxpr8d", "depends_on:dec-w2kk0s", "depends_on:dec-yq0md3"]
paths = ["crates/ktesio-cli/src/runner.rs", "docs/content/docs/run.md"]
tags = ["run"]
+++

`ktb run` holds the OS lock of dec-wxpr8d (`File::try_lock`, never waiting) on `.ktesio/cache/run.lock` from before it reads the slice's tasks until it returns, so one run drives a checkout at a time: a second run exits at once with an environment error (exit 3) that names the holder's pid and the lock file. The lock sits under `.ktesio/cache` beside the state it guards, as the moves lock is (dec-w2kk0s, which replaced the create-new file of dec-70c90d): the file is never deleted and nothing is judged stale. The nested `ktb run` a goal session starts takes it, not the goal run, which already holds its own `<run>.lock`; so two goal runs in one checkout reach their nested runs one at a time, and the second fails fast. A dry run starts nothing and takes none.

A re-plan while the run goes on may drop a task the run read at its start. Such a task is `removed`, never a crash (the old `expect("planned")` aborted ktb): one not reached yet never starts, and when verify fails on a task that no longer exists, the attempt is `removed by a re-plan` instead of `verify failed`, with no outcome and its work left in the tree; the run goes on. Once a task was removed the run passes only when every task the slice now holds is done, and it writes no slice status, leaving the one the re-plan and verify set (dec-yq0md3), so a closed slice stays closed. Tasks a re-plan adds mid-run wait for the next run.

Islam's decision (2026-12-12, decision 1): a crash-safe OS file lock with `File::try_lock`, Rust raised to the minimum it needs; it applies to the run lock as well. Not chosen: waiting for the lock (a run lasts minutes to hours; failing fast says what is wrong), a lock per slice (two runs still race on one tree and index), stashing a removed task's work (the person who re-planned can see it in the tree).
