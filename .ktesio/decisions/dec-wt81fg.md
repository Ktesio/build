+++
id = "dec-wt81fg"
kind = "decision"
title = "The next run ends what a killed run left, by process id and start time"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "implements:int-ctxn13", "depends_on:dec-87gedg", "depends_on:dec-yc1myj"]
supersedes = ["dec-dsnrsj"]
paths = ["crates/ktesio-model/src/signal.rs", "crates/ktesio-hosts/src/exec.rs", "crates/ktesio-verify/src/bounded.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/cap.rs"]
tags = ["run"]
+++

After `kill -9` of `ktb run`, its agent worked on in its own process group, and the next run started a second one beside it: both edits landed in one verified commit. Only goal runs kept a list, by process id alone, so ending what it named could hit a process that got the id since.

Every `ktb run` now lists the agents, checks and commits (with their hooks) it starts while they run: a goal run's go on the goal's list, a plain run's on `.ktesio/cache/run.pids`. A run that has taken the run lock is the only one in the checkout, so what `run.pids` still holds is left over: it is ended, and gone, before an agent starts. A goal run does the same before its first session, when it finds that lock free. A goal session is listed as it starts, not at the first watch 2 s later.

A line is `pid start` on every system: the start time from `/proc/<pid>/stat` with the boot id on Linux (a restarted machine counts ticks from 0 again), `proc_pidinfo` on macOS, `GetProcessTimes` on Windows. `listed_groups` reads the list for every signal, `kill_listed` and the cap's STOP and CONT. A line counts only while its leader still has that start, and when the pid is above 1, fits a `pid_t` and is none of ktb's pid, its process group, its parent (the shell or agent that started it) or the parent's group. `signal::kill` refuses the same targets. Anything else is skipped without a word, a line with no start time from an older ktb included, and an older ktb skips these lines. A line left out only because ktb runs in that session itself stays on the list, for a ktb outside it.

What is listed gets SIGTERM, then SIGKILL after 2 s: git removes its `index.lock` on SIGTERM, and one left by a killed commit would stop every later one.

Every change to a pids file happens under the OS lock `.ktesio/cache/pids.lock`, one for all of them, since a file per goal run would pile up. A pids file that is a link is not used.

Not chosen: append-only lists with a line per removal (no lock, but every reader must net them out); ending a group whose leader is gone, since nothing then proves whose it is; checking each line against the groups ktb started, since nested runs write the file too and an agent that could forge a line can run `kill` itself. Accepted: such leftovers live on, as does what starts in the instant between the spawn and the list, and a commit made at a terminal, which shares ktb's process group.
