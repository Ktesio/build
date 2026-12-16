+++
id = "dec-qyfne6"
kind = "decision"
title = "A goal run stops at the first session whose host failed"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "depends_on:dec-y7ng4d"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["run"]
+++

A goal run passes over a part that is not done after its session and tries the next one. With a spent quota that started a session per part, each failing at once, and the reply listed every part as "not done" instead of the one cause.

It now reads `ExecOut.host_failed` by the rule `ktb run` has (dec-y7ng4d): the run stops with `stopped = "host unavailable: <error>"`, no other part gets a session, and nothing is retried. A rerun starts at the same part. A goal its last session finished passes, whatever its host said after. An interrupted session is reported as interrupted; a session that finished and lingered did not fail.

Without an API error, "the host did nothing" is judged by the work tree, which does not show commits: a session that moved HEAD is passed over like any unfinished part.

Not chosen: a wait and a retry (a quota lasts hours). Accepted: a nested `ktb run` that meets the host failure ends only its own slice; the session around it reports and the goal goes on to the next part.
