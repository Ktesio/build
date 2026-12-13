+++
id = "dec-ncqyzv"
kind = "decision"
title = "ktb forwards terminal signals to the groups it started"
created = "2026-12-13"
links = ["implements:int-xnc5a1"]
paths = ["crates/ktesio-model/src/signal.rs", "crates/ktesio-verify/src/run.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["verify", "run"]
+++

A check runs in its own process group (`detach`, dec-pzx8yv), so the terminal's Ctrl-C never reaches it, and before this nothing ended it once ktb was gone. While a check runs, `run_cmd` holds a `Trap` (raw `sigaction`, SA_RESTART) for SIGINT, SIGTERM and SIGHUP whose handler only stores the signal in an atomic; the wait loop reads it every 50 ms at most, kills the check as at its timeout (its whole group when detached) and exits 128 plus the signal. The handlers before it come back when the check ends, so nothing is installed at startup and cold start is untouched. A signal ktb was started ignoring (`nohup`, a script's background job) is left ignored, so ktb and the check run on as before. Setting a trap forgets a signal caught earlier, and `run_cmd` drops it before its last look at the flag, so a late signal never ends the next check. What runs is kept in one static (`signal::Running`, the target as `kill(2)` takes it), so another thread can end it without knowing what it is: the MCP stdin reader calls `hang_up` at EOF, which kills a running check and ends the server as on SIGHUP (129); a cancelled MCP call can end a check through the same store. A detached check's group is also listed in `KTESIO_GOAL_PIDS` while it runs, so a goal session that kills this ktb still ends it. Every kill goes through `signal::kill`, which refuses 0, 1, -1 and ktb's, its parent's and their groups (dec-dsnrsj); the timeout keeps its `--timeout` rules (dec-av3m1p).

Islam's decision (2026-12-12): handlers on the run and verify paths, and kill a running check's group when the MCP client closes stdin. A check that passed keeps what it left in the background. Not chosen: a handler for the whole process (it would change how every command dies), and treating stdin EOF between checks as a hang-up (scripts that pipe a request and close stdin still get their reply).
