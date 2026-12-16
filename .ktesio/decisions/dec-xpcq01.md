+++
id = "dec-xpcq01"
kind = "decision"
title = "A signal stops ktb run; only a hang-up leaves its slice open"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "implements:int-xnc5a1", "depends_on:dec-ncqyzv", "depends_on:dec-87gedg", "depends_on:dec-wt81fg"]
supersedes = ["dec-ktrhf0"]
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs", "crates/ktesio-hosts/src/exec.rs", "crates/ktesio-guard/src/lib.rs", "crates/ktesio-model/src/progress.rs"]
tags = ["run"]
+++

`ktb run` and a goal run hold the signal trap of dec-ncqyzv for their whole life, so Ctrl-C, SIGTERM or SIGHUP stop the run instead of killing ktb and leaving its agent running in its own process group. `exec` treats the signal like a watcher's stop: SIGTERM to the host's group whatever the host, up to 10 s (`TERM_GRACE`) for the whole group to end, then SIGKILL; `ExecOut.interrupted` says so. A goal session's group gets 15 s, so the nested `ktb run` in it settles and prints its reply first; the goal run then kills the groups its pids file lists.

Nothing more starts: the attempt is not verified and records no outcome, its work stays in the tree, spend rows are settled, a goal run is marked stopped with no cap question open, the partial reply is printed with `interrupted` (run) or `stopped` (goal), and ktb exits 128 plus the signal. A trap set inside a held one changes no handler and keeps what was caught, so a check that `verify` runs for `ktb run` returns an error and the run settles first.

The slice depends on the signal. SIGINT and SIGTERM are someone saying stop: it is marked `stopped`. SIGHUP is a terminal or a connection that went away: it stays open, as after a host failure, so `next` and a bare `ktb run` lead back to it. Before, all three marked it stopped, nothing in `status` named it again, and `next` sent people to an older slice.

`status` names the slice a run stopped last, whatever stopped it, in `stopped`: for a week, while it is still stopped and has a task to run. It is not `next`, since someone may have meant it. The run notes the slice and the time in `meta` (`stopped_slice`), so `status` looks up two keys and the run state keeps its columns. A task whose last attempt failed counts as one to run, here and for the open slice `next` resumes: an interrupted retry leaves the task `failed`.

Islam's decisions: handlers on the run and verify paths (2026-12-12); SIGHUP leaves the slice open, SIGINT and SIGTERM stop it and `status` names it (2026-12-16). Not chosen: stashing an interrupted attempt's work, verifying an attempt that finished as the signal came, and a slice status of its own for interrupted ones. Accepted: a nested run in a goal session gets SIGTERM whatever signal the goal run got, so its slice is marked stopped; running the goal again goes on.
