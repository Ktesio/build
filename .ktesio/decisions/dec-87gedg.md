+++
id = "dec-87gedg"
kind = "decision"
title = "A host's leftover processes end with it"
created = "2026-12-13"
links = ["implements:int-xnc5a1"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
+++

On Unix each host process `exec` starts leads its own process group. As soon as `try_wait` sees the host exit, `exec` sends SIGKILL to that group (through `signal::kill`, so never ktb's own or its parent's, dec-dsnrsj), before the host's pid comes off the `KTESIO_GOAL_PIDS` list. So a helper the host moved to the background, such as `sleep 300 &` from a wrapper script, dies with it and can no longer hold the output pipes open and keep `ktb run` waiting. The stdout and stderr readers then get 5 s (`JOIN_GRACE`) to finish, polled with `is_finished`; both fill shared buffers, so a reader still blocked on a pipe that a process outside the group holds is left to end on its own and `exec` returns what was read. Stdout is kept as raw bytes as they arrive, so a last line without its newline survives an abandoned reader. The prompt writer thread is never joined. So exec returns within its timeout plus about 5 s, plus TERM_GRACE (10 s) when it asks a Claude run to report first. On Windows there is no group to kill; only the 5 s wait applies.

Islam's decision (2026-12-12): kill a host's leftovers after it exits; leave a passed check's background processes alone. A check that passes keeps what it started; only the interrupt and timeout paths end a check's group (dec-ncqyzv). Cost accepted: a host that leaves a daemon running on purpose loses it. Not chosen: waiting on the pipes without a limit (a wrapper that backgrounds a helper hangs the run for as long as the helper lives), and killing processes that left the group (ktb cannot tell them from the user's own).
