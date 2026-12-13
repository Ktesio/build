+++
id = "dec-y7ng4d"
kind = "decision"
title = "A host failure stops ktb run and records no outcome"
created = "2026-12-13"
links = ["implements:int-xnc5a1", "depends_on:dec-aevv0x"]
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
+++

`ktb run` tells a host failure from a model failure. `exec` sets `ExecOut.host_failed` when a host that exited on its own (not stopped, timed out, lingering or interrupted) did not succeed and either reported an error from its model API with a status (a Claude Code result with `is_error` and an `api_error_status` or "API Error" text; an OpenCode `error` event named `APIError` or with a `statusCode` that no later step recovered from), or produced no output tokens (a custom runner: no tokens at all) and left the work tree's fingerprint as it found it. A host CLI that can't start counts too. On a host failure the run skips verify, so no outcome row is written and the tier routing of dec-aevv0x never sees an outage, a rate limit or a spent quota as the tier failing. There is no retry, escalation or backoff: the whole run stops with the task's status `unavailable`, the task row left `planned`, spend settled, any work left in the tree, the slice marked stopped, and the reply printed with `stopped = "host unavailable: <error>"`; `ktb` exits 1, and running the same command again resumes. An error from verify itself no longer drops the reply either: the task is `error`, `stopped` says `verify failed: <error>`, and the run stops.

Islam's decision (2026-12-12): stop the run and leave the task planned, with no backoff loop and no attempt counted (decision 4). Not chosen: a 30/60/120 s backoff and retry (the hosts already retry, and a quota lasts hours), and counting the attempt as a failure. Accepted risk: a real model failure that prints no output and edits nothing is read as a host failure and stops the run instead of escalating.
