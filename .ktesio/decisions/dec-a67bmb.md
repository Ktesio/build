+++
id = "dec-a67bmb"
kind = "decision"
title = "A dead goal run is found by its free OS lock"
created = "2026-12-13"
links = ["implements:int-xnc5a1", "depends_on:dec-nmxjee", "depends_on:dec-gh446r", "depends_on:dec-wxpr8d"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/cap.rs", "crates/ktesio-guard/src/lib.rs", "crates/ktesio-model/src/lock.rs"]
tags = ["run"]
+++

A goal run takes the OS lock of dec-wxpr8d (`File::try_lock`) on `.ktesio/cache/<run>.lock` before it writes its `goal_runs` row, and holds it until the row says how the run ended. A row still `running` whose lock is free belongs to a run whose owner died: a crash, `kill -9`, a lost machine. The next goal run in the checkout, and `ktb run --answer`, reconcile such rows: holding that lock, they set `status='error'` and `ask=''` (only if the row is still running), close its open spend rows and `kill_listed` its pids file. `ktb status` probes the lock without creating anything (`lock_held`) and shows no cap question for a dead run. A lock that can't be taken or checked counts as alive, and so does a row with no lock file: a run from a build before this one, which may still be running (a person who upgrades mid-run and answers its question must not kill it). Such rows are left as they were. Unlike `moves.lock`, a run's lock file is removed once its row is settled, since one file per run would pile up; that is safe because a run id is never reused and a reconciler only acts on a row that is still running.

The cap sums count a spend row as closed when `open = 0 OR run != <this run>`, so a call another run of the goal left open counts as unreported, as dec-nmxjee promises. A run beside a live one of the same goal therefore stops early on its open calls: it fails closed. A nested run waiting for a cap answer stops waiting once the goal run's lock is free, so a goal session that died with the question open doesn't hold it forever; it has no time limit, since a paused question may rightly wait for hours while the person inspects the tree.

Islam's decision (2026-12-12, decision 1): a crash-safe OS file lock with `File::try_lock` (Rust raised to the minimum it needs), used for C4's dead-run check. Not chosen: an owner pid plus start-time column on `goal_runs` (pid reuse and clock skew make it guess, and it needs a schema change). Known risk, as planned: the groups a dead run's pids file lists are killed even if a pid was reused since; `listed_groups` still skips ktb's own group and pids up to 1.
