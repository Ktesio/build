+++
id = "int-xnc5a1"
kind = "intent"
title = "Signals, leftover processes and run state in verify and run"
created = "2026-12-13"
paths = ["crates/ktesio-verify/src/run.rs", "crates/ktesio-hosts/src/exec.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs", "crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/signal.rs"]
tags = ["run"]
+++

One lane intent for all C items: forward terminal signals to check and agent process groups (and kill a check on MCP stdin EOF), kill a host's leftovers and bound pipe joins, close other runs' spend rows and reconcile dead goal runs, stop the run on a host failure without counting it, one ktb run per checkout surviving a re-plan, capped check output, goal-run usage parsed once per line, and whole process-tree kills on Windows. For anyone who presses Ctrl-C during a check or a run, whose MCP client quits mid-verify, or whose host fails or leaves processes behind. One acceptance check per item.

Out of scope: a Windows Job Object, killing the background processes of a check that passed, retrying a failed host.

ac1: Ctrl-C, SIGTERM or SIGHUP sent to ktb while a check runs ends the check's process group within 1 s and ktb exits 128 plus the signal; an MCP client that closes stdin while a verify's check runs ends that group the same way.
ac2: Ctrl-C, SIGTERM or SIGHUP during `ktb run` or a goal run ends the agent's process group within the TERM grace plus 1 s, closes open spend rows, marks the goal run stopped and exits 130.
ac3: a host that exits leaving a background process behind has that process killed, and exec returns within about 6 s instead of waiting for it.
ac4: a goal run's budget counts open spend rows of other, dead runs as closed, and a goal run whose owner is gone is marked error with its pids killed at the next goal start.
ac5: a host failure (an error with no output tokens and no change) stops the run, leaves the task planned and records no failed outcome.
ac6: a second `ktb run` in one checkout exits at once with a lock error, and a task removed by a re-plan mid-run lets the run finish.
ac7: a check that prints hundreds of megabytes keeps ktb's memory bounded and its reply keeps the head and tail of the output.
ac8: a goal session's usage is parsed once per output line, not re-read every watcher tick.
ac9: on Windows a check or agent stopped at its timeout or cancelled is ended with its whole process tree.
