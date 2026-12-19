+++
id = "dec-mf02m6"
kind = "decision"
title = "A dead goal run is found by its free lock, and starts nothing more"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "implements:int-xnc5a1", "depends_on:dec-nmxjee", "depends_on:dec-gh446r", "depends_on:dec-wxpr8d", "depends_on:dec-wt81fg"]
supersedes = ["dec-a67bmb"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/cap.rs", "crates/ktesio-guard/src/lib.rs", "crates/ktesio-model/src/lock.rs"]
tags = ["run"]
+++

A goal run takes the OS lock of dec-wxpr8d (`File::try_lock`) on `.ktesio/cache/<run>.lock` before it writes its `goal_runs` row, and holds it until the row says how the run ended. A row still `running` whose lock is free belongs to a run whose owner died: a crash, `kill -9`, a lost machine. A lock that can't be taken or checked counts as alive, and so does a row with no lock file: a run from a build before the lock, which may still be running. Unlike `moves.lock`, a run's lock file is removed once its row is settled, since one file per run would pile up; that is safe because a run id is never reused and only a row still running is acted on.

The next `ktb run` in the checkout, of a goal or a slice, and `ktb run --answer` settle such a row. Holding the lock, they clear its question, end what its pids file lists (dec-wt81fg), then set `status='error'` and close its open spend rows. `ktb status` probes the lock without creating anything (`lock_held`) and shows no cap question for a dead run.

A session may outlive its goal run and call `ktb run` itself, as its prompt says. With `KTESIO_GOAL_RUN` naming a run that is over or whose lock is free, `ktb run` starts nothing and settles nothing. Without the variable it can still not end the session it runs in, so it leaves that run's row, lock file and list line as they are, for the next `ktb run` outside the session. A nested `ktb run` already at work, which a host may have started in a process group of its own that no list names, asks again before and after each attempt: once its goal run is dead it verifies, commits and starts nothing more, and leaves the slice open.

The cap sums count a spend row as closed when `open = 0 OR run != <this run>`, so a call another run of the goal left open counts as unreported, as dec-nmxjee promises. A run beside a live one of the same goal therefore stops early on its open calls: it fails closed. A nested run waiting for a cap answer stops waiting once the goal run's lock is free; it has no time limit, since a paused question may rightly wait for hours while the person inspects the tree.

Islam's decision (2026-12-12, decision 1): a crash-safe OS file lock with `File::try_lock`. Not chosen: an owner pid plus start-time column on `goal_runs`, which needs a schema change. Accepted: an attempt already running when the goal run dies works on until it ends or the next run ends it.
