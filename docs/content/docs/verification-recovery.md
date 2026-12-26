---
title: "Recover verification"
description: "Inspect an interrupted check or commit before trying again."
weight: 48
extra:
  group: "concepts"
---

When a client times out, leave its files and index alone. From another process in the same checkout run `ktb verify TASK --status`. MCP clients can reconnect and pass `{"task":"tsk-aaaaaa","status":true}` to `verify`. A read never starts a check or makes a commit.

The latest receipt per task lives under `.ktesio/cache/attempts/`. It records an attempt ID, starting HEAD, selected paths and commit request before checks. It omits command output. Terminal replies include the result, outcome number, next step and commit SHA when present.

| State | What to do |
| --- | --- |
| running | Wait and read again. Another verification cannot take its lock. |
| finished | Inspect the SHA and next step. Retry only when `safe_to_retry` is true. |
| unknown | The lock is free without a final receipt. Inspect Git history for the task trailer, the staged changes and any surviving check processes. |
| error or missing | Check the original error and Git. No success is implied. |

Only after reconciling an interrupted operation, use `ktb verify TASK --acknowledge ID` with the exact unknown ID. This acknowledges inspection and runs nothing. A later verification can recover an existing commit from its trailers. For checks likely to outlast the client, use a CLI session in the controlled runner and keep the task ID.
