+++
id = "int-7kc2k6"
kind = "intent"
title = "An unattended run ends at its limits and leaves nothing running"
created = "2026-12-16"
paths = ["crates/ktesio-hosts/src/exec.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs", "crates/ktesio-model/src/signal.rs"]
tags = ["run"]
+++

Unattended runs end when their limits say so, leave no agent working behind them, and name what stopped them. For anyone who leaves `ktb run` or a goal run alone: a terminal that crashes, a machine short of memory, a host whose quota is spent, a git hook that hangs.

Out of scope: spend of a call killed half way (it stays unmetered, dec-nmxjee), retries after a host failure (dec-y7ng4d), and processes that leave the group ktb started them in.

ac1: while an attempt runs, the time ktb's own look at the work tree takes counts toward `timeout_s`: with a git hook that takes longer than 5 s, the attempt is ended at its limit plus at most one look.
ac2: a look at the work tree that gets no answer is stopped after the time between two looks, 30 s at most; it never reads as "no file changed", it removes no lock an agent's git holds, and a suspended ktb is still not charged for the time it was stopped.
ac3: after `kill -9` of `ktb run`, the next `ktb run` in the checkout ends the agent, and any check, the dead run left before it starts another: the task's commit holds one agent's work.
ac4: a listed process is ended only while it is the one listed: same id and same start time, on Linux, macOS and Windows; a line that names another process, a gone one or no start time (a list an older ktb wrote) is skipped.
ac5: a goal session is listed as it starts, so a goal run killed in its first second leaves none behind once the next `ktb run` or goal run starts.
ac6: processes that list and unlist at the same time lose no line of the list.
ac7: a goal session or a nested attempt whose host never started costs nothing: running the goal again says again why it did not start, not that the cap cannot be enforced.
ac8: a goal run stops at the first session whose host failed (an API error with a status), says `host unavailable:` and the error, and starts no other part; an interrupted session, and one that finished and lingered, do not count as that.
ac9: SIGHUP leaves the slice of `ktb run` open, and `status` leads back to it; SIGINT and SIGTERM mark it stopped, and `status` names the slice stopped last and how to go on with it.
ac10: on a host that takes the prompt as an argument, a prompt too long for one argument still reaches it whole; when the system refuses the command line, the error says the prompt is too long, not that the host is missing.
ac11: a host that exits because it does not know a flag ktb passed is named as that, with `ktb doctor`, and `status` does not say to resume the slice as it is.
ac12: a Codex or Copilot rate limit part way through an attempt, in the form the real host prints it, is a host failure: the run stops and no outcome counts against the tier.
