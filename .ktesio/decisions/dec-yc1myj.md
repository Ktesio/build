+++
id = "dec-yc1myj"
kind = "decision"
title = "Windows ends a timed-out or cancelled process with its tree"
created = "2026-12-13"
links = ["implements:int-xnc5a1"]
paths = ["crates/ktesio-model/src/signal.rs", "crates/ktesio-hosts/src/exec.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["run"]
+++

Windows has no process groups, and `Child::kill` ends only the process ktb started (the check's `sh`, the host), not what that process started. So on Windows `signal::kill` with SIGKILL runs `taskkill /T /F /PID <pid>`, which ends the process and its whole tree; every other signal does nothing there, and the probe finds nothing. A check's timeout or interrupt runs it before `child.kill()`, whatever `[verify] detach` says; so do an agent stopped at its time limit, stall or watcher stop, and a cancel through `kill_running` (an MCP client that closes stdin). `exec` and a running check also list their pid in a goal run's pids file on Windows, and `kill_listed` runs `taskkill /T` for each listed pid, so a goal session's leftovers end there too. It costs one spawn, only when something is ended. CI's `windows` job runs the `windows_` tests of ktesio-model and ktesio-hosts on a Windows runner.

Islam's decision (2026-12-12): `taskkill /T /F` on timeout and cancel; no Job Object. Not chosen: a Job Object, which would also end the tree when ktb itself dies, but needs Win32 calls or a new dependency. Limits accepted: `taskkill /T` walks parent pids, so a process whose parent already exited is missed; a host's leftovers after it exits stay (dec-87gedg); and a listed pid reused by another process would have its tree ended, as on Unix, which taking reaped pids off the list keeps rare. Std gives no parent pid on Windows, so there the kill guard (dec-dsnrsj) refuses ktb's own pid and the pids up to 1, not its parent.
