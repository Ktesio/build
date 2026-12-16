+++
id = "dec-wt81fg"
kind = "decision"
title = "The next run ends what a killed run left, by process id and start time"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "depends_on:dec-87gedg", "depends_on:dec-a67bmb", "depends_on:dec-dsnrsj", "depends_on:dec-yc1myj"]
paths = ["crates/ktesio-model/src/signal.rs", "crates/ktesio-hosts/src/exec.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs"]
tags = ["run"]
+++

After `kill -9` of `ktb run`, its agent worked on in its own process group, and the next run started a second one beside it: both edits landed in one verified commit. Only goal runs kept a list, by process id alone, so ending what it named could hit a process that got the id since.

Every `ktb run` now lists the agents and checks it starts while they run: a goal run's go on the goal's list, a plain run's on `.ktesio/cache/run.pids`. A run that has taken the run lock is the only one in the checkout, so what `run.pids` still holds is left over: it is ended, and gone, before an agent starts. The run settles dead goal runs too, as the next goal run does (dec-a67bmb). A goal session is listed as it starts, not at the first watch 2 s later.

A line is `pid start` on every system: the start time from `/proc/<pid>/stat` with the boot id on Linux (a restarted machine counts ticks from 0 again), `proc_pidinfo` on macOS, `GetProcessTimes` on Windows. STOP, CONT and KILL reach a listed group only while its leader still has that start, on top of the rules of dec-dsnrsj. A line with no start time, from an older ktb, is skipped, and an older ktb skips these lines.

Every change to a pids file happens under the OS lock `.ktesio/cache/pids.lock`, one for all of them, since a file per goal run would pile up. A pids file that is a link is not used.

Not chosen: append-only lists with a line per removal (no lock, but every reader must net them out); ending a group whose leader is gone, since nothing then proves whose it is. Accepted: such leftovers live on, as does what starts in the instant between the spawn and the list.
