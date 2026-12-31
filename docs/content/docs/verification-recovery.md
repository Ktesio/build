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

## When an attempt stops

A finished receipt with `next: stop` ends automatic retries, even when a different check failed this time. `failed_check` gives the one-based command position and source when available. Compare it with the original `ran` list. The receipt excludes commands and output.

1. Keep the edits and capture `ktb verify TASK --status --json` and the outcome number. The next verification replaces this receipt. Check the original checkout, Git history and any stash named by the run.
2. For a local plan with an active intent, run `ktb workflow inspect TASK --json`. Otherwise have the operator reconcile the task and goal first. Reconcile any pending operator action first. A dry run grants no authority. Do not acknowledge a finished attempt, reset the plan or commit by hand.
3. Request an explicit, time-limited repair of this task with a scope and budget. After an approved edit, inspect the changed snapshot again. Request a new single-use [verification approval](@/docs/workflow.md#approve-and-run-one-action). Without approval, leave the task stopped.
4. Verify the same task through the runner. Check its new receipt, outcome and commit. Prior outcomes remain in the task history. A new failure can stop again.

## Compare attempts

Run `ktb workflow attempts TASK --json` in the same checkout. It follows local receipts newest first, up to 20, with `more` when an older link remains. New receipts can show command time (`duration_ms`), reused checks (`reused`) and `failure_kind` for a check failure, timeout, infrastructure error, pause or other verification failure. A refusal before verification starts can have no receipt. History is local to the cache. Only the current receipt guides recovery. A timeout diagnosis never grants a retry after a stop.

## A client disconnects during commit

Suppose the host stops waiting after five minutes. Its request deadline and the verification timeout are separate. Reconnect in the same checkout and inspect the receipt before starting another worker.

```sh
ktb verify tsk-aaaaaa --status --json
git log -5 --format='%H %B' --grep='Ktesio-Task: tsk-aaaaaa'
git status --short
```

If the receipt is finished, compare the SHA with Git history and check the recorded paths. Report an existing commit once. An interrupted run may leave check or hook processes behind. The next local run reaps its own orphaned children and stops before dispatch if verification is unresolved. Reconcile any pending [controlled action](@/docs/workflow.md#recover-an-interrupted-action) separately. Acknowledging a verification does not authorize another deployment.
