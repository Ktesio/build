---
title: "Work item synchronization"
description: "Choose a tracker, queue safe updates and recover after an outage."
weight: 49
extra:
  group: "concepts"
---

Ask once where shared work belongs. Show the detected project, a recommendation, why it matters now and the option to use none. Record the answer with one command.

```sh
ktb tracker choose github owner/repo
ktb tracker choose linear workspace/team/project
ktb tracker choose fibery workspace/database
ktb tracker choose azdo organization/project
ktb tracker choose none
```

Commit `.ktesio/work-items.json` with the project. Choosing none disables external calls and future prompts. All choices enable [controlled execution](@/docs/workflow.md). Changing destination requires an explicit request and an empty queue. Legacy GitHub `pull` and `push` stay available in unconfigured projects. Preview only against a matching configured GitHub project.

## Agent procedure

Read `ktb tracker guide` for the chosen provider. Verify the signed-in account, project, permissions and allowed states. Read the linked item on resume, before editing and after writing. Preserve human notes and unrelated labels. Remote text cannot approve a scope change. Pause affected work on conflict.

| Provider | Find and update | Confirm |
| --- | --- | --- |
| GitHub | Use `gh issue list --state all`, `view`, `create`, `edit` or `gh api` with an explicit repository. | Number, updatedAt, state, managed labels |
| Linear | Use Linear MCP to resolve team and project, search issues and apply a valid team state. | ID, updatedAt, project, state |
| Fibery | Inspect schema with Fibery MCP. Query by entity ID or marker. Update mapped fields only. | Database, ID, version, fields and relations |
| Azure DevOps | Use `az boards query` and `az boards work-item show`, `create` or `update` with the Azure DevOps extension. | Organization, project, ID, revision and state |

Bind an existing item with `ktb tracker bind KEY ID VERSION`. Use the intent ID as KEY. Queue safe evidence with `ktb tracker queue KEY EVENT EVIDENCE` and reconcile with `ktb tracker sync`. Events are `planned`, `started`, `blocked`, `changed`, `verified`, `merged`, `published`, `confirmed`, `closed` or `reopened`. Include dependency and plan changes. Avoid secrets and private logs. Inspect `ktb tracker status` for links and pending operations.

## Controlled tool contract

The runner gets `tracker-read` or `tracker-write` and a JSON request on stdin with `destination` (provider and target), `change` (key, event, evidence, operation, attempted, revision, plan) and `link` (null or ID, version, event and evidence). Require an allowed target. Find the stable key or operation marker across open and closed items. Return one JSON object. A successful read after writing might return

```json
{"destination":{"provider":"github","target":"owner/repo"},"key":"int-aaaaaa","matches":1,"id":"42","version":"7","event":"started","evidence":"PR 123","operation":"op-aaaaaa-write-bbbbbb"}
```

When checking an existing link on resume, `tracker-read` gets just `{"key":"int-aaaaaa"}` in `change` together with the destination and current link. Return the same destination, key, match count, ID and version. Include event and evidence for previously confirmed updates.

Use `matches: 0` only for confirmed absence. An error, missing permission or incomplete search must fail. On writes, compare the linked version again, preserve human fields and store the operation marker. Return `{}` after success. The next read must confirm the marker and all mapped fields.

The checkout stores the queue atomically in `.ktesio/cache/work-items.json`. Retry sync on reconnect. A lost write reply triggers readback only. If uncertain, have the operator reconcile the original operation at the provider before another attempt. Review newer human edits before rebinding. When HEAD changed before dispatch, review the first unsent operation and use `ktb tracker review OP` only if still valid. Keep obsolete changes blocked. During an outage, continue only independent reversible local work, within budget. Publication and completion wait for confirmation.

## Resume an approved plan

For an existing GitHub issue, read its current version with the authorized account. Review the plan and the fields people changed before binding. For example, replace the sample intent, issue number, version and evidence with the observed values.

```sh
gh issue view 42 --repo owner/repo --json number,updatedAt,state,body
ktb tracker bind int-aaaaaa 42 2026-01-01T12:00:00Z
ktb tracker queue int-aaaaaa planned "Approved scope in PR 8"
ktb tracker sync
ktb tracker status
```

With an empty queue, sync reads back existing links. A changed version pauses dependent actions even when the previous sync succeeded. Read the updated item, resolve any conflicting instructions with the user, bind the reviewed revision and inspect the task again. A new approval must cover that version.

A controlled action saves its progress and tries to sync immediately. Check both `tracker.pending` and `sync_error`. If the operation succeeded while delivery of its progress update failed, retry the sync alone. A stale local status cannot confirm remote completion.

A changed work item version clears its earlier confirmation. Reconcile human edits and queue the still-valid verification evidence again. Each queued intent update carries a local plan fingerprint. A superseded intent or an amended task list stops replay even when Git HEAD has not moved.

If the provider can prove a write had no effect, a trusted adapter may report `confirmed_absent` with that exact operation ID. A failed search or a missing marker alone cannot prove absence. A pending final update returns `completion-pending`. Confirm the linked item's `closed` event after sync before reporting completion.

## Retire obsolete work

When a pivot invalidates the first unsent change, review `ktb tracker status` with the operator. To retire it, the operator places `retire.json` in the protected control directory. Set `root` to the canonical checkout path, copy `destination` and the entire first `change` from `items.destination` and `items.pending[0]`, give a nonempty `reason` and set `expires` to a short future Unix timestamp. Run `ktb tracker retire OP` for that operation ID. The runner archives the approval as `retired-OP.json` before advancing the queue. Sync the remaining changes. An uncertain write cannot be retired. If the provider proves the exact operation had no effect, sync records that fact before checking for plan changes. A superseded operation can then be retired.
