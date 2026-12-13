+++
id = "dec-yc1myj"
kind = "decision"
title = "Windows ends a timed-out or cancelled process with its tree"
created = "2026-12-13"
links = ["implements:int-xnc5a1"]
paths = ["crates/ktesio-model/src/signal.rs", "crates/ktesio-hosts/src/exec.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["run"]
+++

Windows has no process groups, and `Child::kill` ends only the process ktb started (the check's `sh`, the host), not what that process started. So on Windows `signal::kill` with SIGKILL spawns `taskkill /T /F /PID <pid>`, which ends the process and its whole tree; every other signal does nothing there, and the probe finds nothing. A check's timeout or interrupt starts it before `child.kill()`, whatever `[verify] detach` says; so do an agent stopped at its time limit, stall or watcher stop, and a cancel through `kill_running` (an MCP client that closes stdin). `exec` and an active check also list their pid in a goal run's pids file on Windows, with the process's start time (`GetProcessTimes`), and `kill_listed` spawns `taskkill /T` only for a listed pid whose start time still matches, so a goal session's leftovers end there too. Lacking that check, a recovery after a crash or reboot, or the list read after a session's tree kill (where every listed process is already dead), would end the tree of whatever process got the pid since, its parent shell or terminal included. It costs one spawn, only when something is ended. CI's `windows` job tests the `windows_` cases of the signal and exec code on a Windows machine.

Islam's decision (2026-12-12): `taskkill /T /F` on timeout and cancel; no Job Object. Not chosen: a Job Object, which would also end the tree when ktb itself dies, but needs a job set up around every spawn through Win32 APIs or a new dependency. Limits accepted: `taskkill /T` walks parent pids, so a process whose parent already exited is missed; a host's leftovers after it exits stay (dec-87gedg); a listed process that exits and whose pid is taken in the moment between the start-time check and `taskkill` would have its tree ended; and `taskkill /T` also ends a process whose parent pid is a listed pid's but which an earlier owner of that pid started. Std gives no parent pid on Windows, so there the kill guard (dec-dsnrsj) refuses ktb's own pid and the pids up to 1, not its parent.
