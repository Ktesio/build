+++
id = "dec-ktrhf0"
kind = "decision"
title = "ktb run stops on a terminal signal and settles its state"
created = "2026-12-13"
links = ["implements:int-xnc5a1", "depends_on:dec-ncqyzv", "depends_on:dec-87gedg"]
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
+++

`ktb run` and a goal run hold the signal trap of dec-ncqyzv for their whole life, so Ctrl-C, SIGTERM or SIGHUP stop the run instead of killing ktb and leaving its agent running in its own process group. `exec` treats the caught signal like a watcher's stop: SIGTERM to the host's group whatever the host, up to TERM_GRACE (10 s) for the whole group to end, not only its leader, then SIGKILL; `ExecOut.interrupted` says so. A goal session's group gets 15 s, so the nested `ktb run` in it, which gives its own agent the 10 s, still settles and prints its reply before anything is killed. A goal run then kills the groups its pids file lists (`kill_listed`), which ends the agents of a nested run that was killed before it could settle. The run then starts nothing more: the attempt is not verified and records no outcome (an interrupt is not a model failure), its work stays in the tree rather than in a stash, spend rows are settled, the slice and the goal run are marked stopped with any open cap question cleared, the pids file goes, the partial reply is printed with `interrupted` (run) or `stopped` (goal), and ktb exits 128 plus the signal, as `verify` does: int-xnc5a1#ac2's "exits 130" is read as 130 for SIGINT, 143 for SIGTERM and 129 for SIGHUP. A trap set inside a held one changes no handler and keeps what was caught (only the outermost trap forgets an earlier signal, narrowing dec-ncqyzv), so a check that `verify` runs for `ktb run` returns an error instead of exiting and the run settles first. The goal watcher lists the session's own group in the pids file on its first tick and takes it off once the session is reaped, so a later run can end a session whose goal run died.

Islam's decision (2026-12-12): handlers on the run and verify paths (decision 3). Not chosen: stashing an interrupted attempt's work (the person who pressed Ctrl-C wants to look at it), and verifying an attempt that finished just as the signal came (verify is new work).
