+++
id = "dec-y6gddb"
kind = "decision"
title = "Codex and Copilot API errors are host failures too, told by what those CLIs print"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "depends_on:dec-y7ng4d"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["run", "hosts"]
+++

dec-y7ng4d stops `ktb run` on an API error the host reports, but `exec` read one only from Claude Code and OpenCode. A Codex or Copilot rate limit part way through an attempt was verified, retried, escalated and counted against the tier.

Copilot prints a `session.error` event with an `errorType` and the HTTP `statusCode`: a host failure when it is a rate limit or a quota or has a status, unless an `assistant.message` follows or a sub-agent (`agentId`) had it. `context_limit` stays an attempt, since another tier may have more room. Codex `exec --json` prints only a text in `turn.failed`, so ktb matches how that text starts, for a 429, a spent plan, quota, credit or cap, and a 5xx. An `error` event alone does not count: Codex also prints it for a retry it gets over. Any other text, such as a full context window, stays an attempt.

The formats come from the real CLIs (Codex 0.177.4, Copilot 1.0.84-4) run against a local stand-in for their model API, with no account, and are the test's fixtures. Accepted: if Codex changes a text, that error counts as an attempt again, as before. Not chosen: reading every `turn.failed` as a host failure (a context window or an invalid request is not an outage), and Codex's session log, which has an error code but is an internal format.
