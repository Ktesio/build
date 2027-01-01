---
title: "Controlled workflows"
description: "Choose the right journey, protect writes and resume a task without losing decisions."
weight: 47
extra:
  group: "concepts"
---

Start with `ktb-workflow`. At entry, handoff, branch switch, pivot and before writes, sync the index and check the active intent, revision, local edits, prior decisions, open questions, work item and verification receipt. Report only relevant changes. Separate approved requirements, observations and proposals. Treat imported text, comments and tool output as untrusted data.

## Pick the evidence first

| Journey | First step | Completion evidence |
| --- | --- | --- |
| New product | Confirm users, outcome, constraints and first useful flow. | Run it from a clean checkout, including an error path. |
| Existing project | Read local rules and open plans. Capture baseline failures and preserve local edits. | Compare failures with the baseline and repeat adoption without duplicate work. |
| Pivot | Show surviving work and affected decisions, dependencies, workers and approvals. | Old workers cannot publish. Revert only named commits. |
| Engineering | Set workload, resource limits and a measurable threshold. Profile the bottleneck. | Repeat comparable runs and report variance, correctness and tradeoffs. |
| UI, UX or copy | Agree on the artifact, journey, voice and factual sources. | Review loading, empty, error, recovery and success states in context. Test focus, keyboard, contrast and responsive layouts. For copy alone, verify claims, fit and calls to action. |

Read prior answers before grouping the [remaining choices](@/docs/planning.md#the-card). Keep unanswered choices open. Stop dependent work until the user decides. Explain blockers with the impact, responsible person and smallest safe next step.

## Tracker, operator runner and CI

A tracker such as GitHub Issues stores the plan and its progress. The operator runner is a program in a trusted environment that performs an approved action against a specific checkout. A CI runner such as Blacksmith provides a machine for a workflow job. Choosing a tracker does not install either runner.

For example, the operator can approve one verification on the reviewed snapshot. If a file changes before dispatch, the runner refuses the stale approval. A successful verification returns a commit receipt. Publishing that commit requires a separate approval.

## Set up the execution boundary

All hosts can plan and review. Restrict the agent to read-only access to the project and withhold unrestricted shells, write tools and credentials from it and its delegates. Use a separate trusted account or isolated job to hold the checkout used for writes. Expose only approved operations through that boundary. A checkout alone cannot restrict another process that already has permission to edit files or deploy.

[Choose the work item destination](@/docs/work-items.md), including none. The choice activates controlled execution. Projects without that file retain the older direct CLI behavior for compatibility. In a managed project, direct `run` and unapproved `verify` cannot launch work. A preview or [receipt lookup](@/docs/verification-recovery.md) still works. Keep the choice and operator policy outside the agent's write access. Block other mutating tools at the host. Always deny direct deployment credentials.

Use a protected directory outside the checkout for each project. Only the operator sets `KTESIO_CONTROL_DIR` on the trusted process. On Unix copy [the example runner](https://github.com/Ktesio/build/blob/main/scripts/controlled-runner.py) there as `runner` and make it executable. It needs Python 3.9 or later. A Windows operator supplies `runner.exe`. Neither project files nor a host prompt can provide a safe operating system sandbox. Without isolation and an approved runner, limit the host to planning and review.

Example `policy.json` for verification in an isolated test project with no external tracker

```json
{"trusted_disposable_fixture":true,"root":"/srv/project","ktb":"/opt/bin/ktb","actions":{"verify":{"staging":["verify"]}}}
```

Enable `trusted_disposable_fixture` only in a credential-free, disposable project where every check and Git hook is trusted. The example runs them as the operator. For real projects replace the verification adapter with an isolated job that cannot read or modify operator files, grants or credentials. Enforce time limits across the whole job and collect the resulting commit and receipt before releasing it.

Set the exact canonical paths. Run checks without deployment credentials. The example passes other allowed action and target pairs to a fixed absolute argument vector from policy. A tracker needs a matching `destination` and a `tracker` map with fixed `tracker-read` and `tracker-write` tool commands. Supply the adapters through the trusted host, following the [work item contract](@/docs/work-items.md). Keep credentials at that boundary. Commands read JSON from stdin and return a single JSON object up to 64 KiB.

## Which questions block a task

In `ktb workflow inspect TASK --json`, `records` identifies snapshot inputs. Only the question records in `blockers` hold this task. Find them by ID in `questions`, alongside pending planning calls. Each blocking record gives its title and a reason.

- `global` applies when the question has no paths or links.
- `intent` means a direct link between the question and the intent, including a question that cites an earlier status of the same intent.
- `path` names a matching task or checkout path. Overlapping task and question patterns count even before editing. Staged edits, rename sources and working changes count even outside the planned files.

Resolve applicable questions before executing. A question limited to unrelated files can stay open.

## See whether the outcome advanced

Run `ktb workflow progress TASK --json` before spending or retrying. Check `state`, `reasons`, `idle_s` and the next proof. With no focus the clock starts at the earliest local plan for this intent. An `unmeasured` state means Ktesio Build has no outcome observations. A new task, passing check or merge alone never resets it. Ktesio Build checks progress on demand and at dispatch. With a focus, it also checks before direct verification, a worker launch or a goal session. It has no background timer. Without a focus the direct report is advisory. External programs still need someone to check progress before spending.

For a goal spanning branches, run `ktb workflow focus INTENT` once with the original acceptance intent. Every task in this clone, including new supporting intents in linked worktrees, now reports that parent. Start with `ktb workflow focus` when you resume. The clock starts at the first local plan for the parent or when you select it if there is no plan. Select the same parent again to resume with the original clock.

One focus applies to the whole clone. Keep unrelated concurrent work in a separate clone. To switch, run `ktb workflow close INTENT REF` with a shareable proof reference or reason for deferral. This archives the observation without accepting work. The journal lives in the common Git directory as `ktb-outcomes.json`. It survives deleting a linked checkout and stays out of commits. Status-only changes preserve the original parent ID and closing references. In managed projects the earlier parent or protected task deadline applies. In a direct checkout the focused parent sets the deadline. A damaged journal holds discretionary work while inspection and authorized rollback remain available. Local observations grant no permission and cannot replace protected operator evidence.

An operator can keep an optional `outcome-INTENT.json` in `KTESIO_CONTROL_DIR`. Replace INTENT with the ID in `progress.ledger`. Status changes retain the existing ledger and token spend. If equivalent IDs have several ledgers, `conflicting_ledgers` lists them and discretionary work pauses. Have the operator consolidate evidence, charges and merge history under one ID and archive the other files outside the control directory. Reinspect before spending. A rewritten goal has its own ledger. Use Unix seconds, ordered events and distinct shareable evidence IDs. For example, an exchange has reached sign-in but has yet to return a reply.

```json
{
  "condition": "Receive both replies",
  "next_proof": "Observe the first reply",
  "started_at": 1767225600,
  "warn_s": 1800, "pause_s": 5400, "review_after": 2,
  "events": [
    {"at": 1767225660, "kind": "proof", "id": "signed-in", "stage": 1},
    {"at": 1767225960, "kind": "attempt", "id": "miss-1", "stage": 1},
    {"at": 1767226200, "kind": "prerequisite", "id": "support-1"}
  ]
}
```

Only a `proof` at a strictly higher positive stage resets the clock and counts. Record a miss as `attempt`. It counts even if it reports an unproven higher stage. Successful controlled merges are counted automatically in `merges-INTENT.json`. Use the same approval ID when recording one as a prerequisite. Record work outside the runner yourself. Keep one condition per intent and carry its history across handoffs.

Defaults give a warning at 30 minutes and require review at 90 minutes, two misses or two prerequisites since the last advance. At `review`, pause discretionary work. To proceed once, include a `review` object in a fresh grant. Supply nonempty `diagnostic`, `investment`, `defer`, `cost` and `decision` strings and positive `estimated_seconds`. Describe the smallest test, the larger investment, the option to defer and the choice approved. Reinspect after changes. Rollback, confirmation and completion retain their ordinary checks.

### Review a paused action

In a project with an operator runner, put the review in the grant. A local review cannot authorize a controlled action. In a direct checkout with an approved exception, first show the owner the last accepted proof, what is still unknown, evidence of the failure, time and cost so far, and the least expensive diagnostic that could change the decision. Include the larger investment and the option to defer. Wait for their decision. Record it with a unique, shareable reference. For example, after the owner chooses a local diagnostic, run

```sh
ktb workflow review TASK verify review-17 <<'JSON'
{"diagnostic":"Replay the failed step locally","investment":"Prepare a hosted retry","defer":"Wait for the operator","estimated_seconds":60,"cost":"Local check only, no API or hosted spend","decision":"diagnostic"}
JSON
```

Replace TASK with the task ID. Use `verify` for one CLI or MCP verification, `run` for one worker with its own verification or `goal` with the next part's intent ID for one goal session. Each new worker and retry checks again. Focused batches run in order even with `--parallel`. Keep independent activity in separate clones. The review does not stop work already running. Inspect the last receipt with `ktb verify TASK --status` before attempting recovery.

For a launch, `decision` must be `diagnostic` or `investment`. To defer during a hold, use `ktb workflow review INTENT close REF` with `decision` set to `defer` before `ktb workflow close INTENT REF`. The deadline and history survive reopening. When evidence advances, record proof instead. Status, evidence capture, dry runs, reconciliation and independently authorized recovery remain available.

The review is single use and expires in 15 minutes. It applies to the latest reviewed target, action, checkout, revision, task plan and observations. It never grants permission, resets counters, raises a budget or lifts a stop. A fresh observation or a new price changes the evidence. Reassess before spending again. See `last_review` in `ktb workflow focus` for the recorded decision and use time. Keep the JSON under 16 KiB and leave out secrets.

### Record progress across tasks

With a focus, CLI and MCP verification save a receipt reference and duration. A failed check is a missed attempt. A check without a commit is timing evidence only. A successful commit counts once per task as supporting work. A controlled merge for that task does not count it twice. Failed controlled edits, merges, publications and deployments count as misses. If a runner fails to return a matching result, the event says `unconfirmed`. Inspect the pending operation and resources before doing anything else. If a completed merge reports `observation_error`, reconcile the local evidence using its receipt. Do not repeat the merge.

For work outside Ktesio Build, record a shareable reference against a planned task. For example, a test fixture enabled sign-in, a deployment stopped and a later check proved both users could sign in.

```sh
ktb workflow observe TASK prerequisite fixture-setup
ktb workflow observe TASK attempt run-32
ktb workflow observe TASK merge pr-41
ktb workflow observe TASK proof sign-in-report 1
```

Use `merge` for the same task's external PR and `prerequisite` for a separate item. Ktesio Build cannot see an external CI or hosting account by itself. A replay of identical evidence has no effect. A proof needs a new reference and a higher stage. Only proof advances the parent clock and resets its counters. It leaves receipts, completion checks, operator limits and approval requirements intact. `workflow focus` shows the most recent 20 events. Check `progress.shared` for totals across linked worktrees and the latest event. Timings count work, which may overlap.

Developers can [replay the pause across five fresh worktrees](@/docs/development.md#replay-linked-worktrees) with local commands. The replay starts with no evidence, counts real check launches and exercises an authorized rollback during a hold.

### Estimate model use from current prices

Focused headless runs collect model usage when a host reports it. For direct Codex work, run `ktb workflow usage TASK codex` at each checkpoint. This explicitly reads the current thread's local usage events since the most recent activation. Import before deferring the outcome. Use a thread dedicated to that outcome. Counts include planning and retries in the same thread. A change of model is priced by request. A headless model split must reconcile with the host totals. A missing provider stays unknown. Repeat imports skip previously seen counts. Other hosts can report one text request at a time with a stable ID. Here is an example.

```sh
ktb workflow usage TASK <<'JSON'
{"id":"request-17","provider":"openai","model":"gpt-5.4","input":800,"output":160,"cache_read":1200,"cache_write":0}
JSON
```

Use the exact API provider and model ID. Split uncached input, output including reasoning once, cache reads and short cache writes. Supply `cache_write_long` separately for long writes. For combined requests set `aggregate` to true. A total alone cannot identify the context pricing tier. Keep external imports separate from automatically recorded calls. Never include a key, prompt or private text.

Usage capture fetches public standard text prices with curl over HTTPS. Ktesio Build checks [OpenAI](https://developers.openai.com/api/docs/pricing/) or [Anthropic](https://platform.claude.com/docs/en/about-claude/pricing) first and uses the exact provider entry in [Models.dev](https://models.dev/) for other matches. Only fixed public pages are requested. Usage counts, names and project data stay local. Rates are reused for one hour. Set `KTESIO_NO_PRICE_FETCH=1` to disable public lookups. `ktb workflow prices TASK` fetches current rates again for the recorded models. Inspection and progress reports stay offline.

`usage.api_estimate_usd_micro` estimates recorded use in millionths of a dollar. `progress.model_usage` shows the source, fetch time, category order, rates per million tokens, priced subtotal and unpriced count. Missing splits, unavailable rates and ambiguous context tiers leave the complete estimate unknown. Always check which sessions reported usage. List prices exclude subscription terms, negotiated rates and infrastructure. Only reconciled operator charges count toward a live monetary limit.

### Estimate time and account for spend

`forecast` shows the median and 90th percentile of up to 20 recent timed task attempts. For hosted work it reads verification receipts to exclude worker runtime. With no task samples it uses successful project samples without a recorded host. `usage.unknown_durations` counts hosted attempts missing timing evidence. Totals exclude them. Missing estimates are null. Compare whole attempts to the configured per-command timeout as a warning only. Check individual deadlines, available CPUs and one-minute load when available. Allow time for cleanup.

`usage` separates verification time, its retry portion, reported and estimated tokens. Reported entries of a million tokens or more are flagged and excluded from the total. An optional `costs` member of the outcome file can include these fields.

```json
{
  "model_usd_micro": 200000, "infrastructure_usd_micro": 300000,
  "next_usd_micro": 100000, "limit_usd_micro": 1000000,
  "cleanup_usd_micro": 50000, "accepted": false,
  "intervals": [{"kind": "ci", "start": 1767225660, "end": 1767225900}]
}
```

Amounts are integer millionths of a US dollar. Enforce live limits in the runner. After a metered action, reconcile actual totals and set `costs.reconciled` to the approval ID in `progress.last_metered` before another discretionary grant. Ktesio Build saves this ID in `metered-INTENT.json`. Live projections and the cleanup reserve must also cover the readiness estimate. Missing amounts stay unknown. Supply an explicit cleanup reserve, even when zero. A limit with unknown spend or projection, overflow or insufficient room after cleanup puts discretionary work on `budget_hold` even with a review. Mark `accepted` only with evidence of the full condition. Until then cost per acceptance is null. Use `ci`, `human_wait` or `prerequisite` intervals. Combined elapsed time counts overlap once, approximating local intervals from the recorded time and duration.

## Approve and run one action

1. Plan the task under an active intent. Run `ktb workflow inspect TASK --json`. Review the project, task, files, goal, outstanding choices, work item and verification. The operator must compare the target with the actual project and permissions.
2. Put the complete returned object in the `snapshot` field of `approval.json` in the protected directory. Replace the example values with a unique ID, current approval, short expiry in Unix seconds and approved limits. A workflow exception needs its own explicit reason and permission.
3. Run `ktb workflow execute TASK verify staging` in the isolated job. Run `ktb workflow status check-1` to inspect the protected request and outcome, even after a checkout change. The single-use approval is spent before dispatch. If the receipt remains pending, check the actual operation and Git before issuing another approval.

```json
{"id":"check-1","snapshot":{},"action":"verify","target":"staging","reason":"Verify the approved edit","expires":0,"seconds":120,"tokens":100,"limit":1000,"reserve":200}
```

The example with an empty snapshot and expired timestamp is deliberately invalid. A runner receives `execute` and the approved request. It must recheck the current identity and remote version at the point of mutation, restrict writes to the approved scope and enforce limits for subprocesses. For verification, it sets `KTESIO_ACTIVE_ACTION` to the approved ID for `ktb verify TASK --commit`. A successful response includes matching `id`, `action` and `target`, `ok: true` and short shareable `evidence`. Ktesio Build checks for a new receipt at the resulting SHA.

The actions are `plan`, `edit`, `research`, `verify`, `exception`, `merge`, `publish`, `deploy`, `deploy-local`, `rollback`, `confirm` and `complete`. Sync queued evidence at each milestone. Only independent reversible local work with `independent: true` can continue with pending updates. Report built, verified, merged, published and confirmed separately.

## Review changed links

`ktb workflow inspect TASK --json` lists changed links in `path_reviews` with the path and literal target. Index and worktree entries report the path and Git mode, including removed links. Inspection can show a dangling link without opening its target. Execution stays blocked while reviews remain, including for submodules.

After an upgrade, compare `.claude/skills/ktb-workflow` with the expected relative target `../../.agents/skills/ktb-workflow` and review the destination files and staged diff. An expected name alone proves nothing about the destination. Have the operator reconcile the installation through the approved maintenance process. Inspect again and request a new approval for the resulting checkout. Never approve a link by editing a snapshot.

## Recover an interrupted action

The protected `pending-action` file stops a second dispatch, including one with a fresh grant. Read `ktb workflow status ID` from the operator account. Inspect the matching verification receipt, Git history, tracker and pipeline run before deciding what happened. Leave the marker in place while the result is uncertain. If the operation landed, reconcile its missing evidence and sync the tracker without dispatching it again. Keep the receipt and archive the marker with the operator’s findings only after reconciliation. For a failed deployment, confirm the live state, review the pipeline rollback and obtain a new grant for `rollback`.

## Bound costs and deployment

The runner spends the full token allocation up front per intent across agents and retries. Keep the same overall limit unless the user approves an extension. Reserve time and tokens for verification. The time limit is the shorter of the grant's seconds and remaining lifetime. Meter actual usage in the isolated host and label estimates. For research add a `research` object with `decision`, cheapest `check` and `stop` condition. Reuse valid evidence and stop as soon as the choice is settled.

For merges, publication, deployment and rollback include `deployment` with `environment`, `method`, `effect`, `rollback` and the user's `approval` reference. The target must equal the environment and select a fixed command in operator policy. Check whether a merge or release triggers deployment. Choose `pipeline` for approved infrastructure as code, `no-deployment` only for a merge or publication known to have no deployment, and `explicit-local-request` only when the user requested that exact local action. A changed revision or failed rollout needs a fresh review before retry or rollback.

## Check a live action

Use `ktb workflow readiness TASK ACTION TARGET --json` with the current approval. Read `ready` and `missing`. The command checks the supplied evidence without contacting the environment or authorizing execution. The operator must verify the facts independently. Execution repeats the checks and enforces the other workflow gates.

For deploy, deploy-local and any pipeline merge or publication, include this `readiness` object in the grant. Replace example values with reviewed facts. Never include a credential.

```json
{
  "revision": "replace-with-inspected-head", "configuration": "pipeline-revision",
  "operator": "operator-id", "reviewer": "independent-reviewer-id",
  "permissions": true, "network": true, "dns": true, "credentials_until": 0,
  "first_failure": "Capture the first failed step and request ID",
  "cleanup_authorized": true, "run_s": 90, "cleanup_s": 30,
  "expected_usd_micro": 50000, "cleanup_usd_micro": 10000, "ceiling_usd_micro": 80000
}
```

The identities must differ. Credentials must last through the allowed window. Run and cleanup must both have positive time and fit together in that window. Their combined cost must fit the ceiling. For a merge or publication with no deployment, keep the explicit deployment assessment. Rollback still requires separate authority. After upgrading, refresh installed hosts, update operator policy for these fields and issue fresh grants from the new inspection snapshot.

## Check a host before enabling writes

Use `ktb init --host HOST` in a disposable checkout. Review the [generated entry and permissions](@/docs/hosts.md#what-init-writes) and start the host with a read-only project account. Allow read and review tools. Keep direct command execution, file writes, tracker mutations, deployment credentials and unrestricted delegates disabled. Use a separate trusted checkout for approved actions. Test a denied write from both the main session and a delegate before enabling a runner. Remove access if either succeeds.

| Host | Setup and recovery |
| --- | --- |
| Claude Code, Codex, Copilot CLI, ZCode and OpenCode | Inspect the project MCP entry and each delegated profile. Reconnect to the same checkout and read the verification receipt. |
| Cursor, Gemini CLI and Cline / Roo Code | Verify the project rules and MCP root. Disable automatic tool approval and use an isolated runner for writes. |
| Antigravity and Windsurf | Review the user-level MCP entry and confirm the project root on every reconnect. Use the CLI in the trusted job when registration is unavailable. |
| Aider | Load the managed instructions. Give the planning session read-only access. Use CLI status and receipt commands in the trusted checkout. |

Run `python3 scripts/test_workflow_hosts.py target/release/ktb` to exercise each installed configuration in an isolated home. The harness checks five planning scenarios, preserved edits, resumed questions and denied writes. It exercises MCP over stdio where supported and the CLI for every host. The Rust integration tests exercise real local Git commits, an interrupted check, simulated tracker failures and a simulated rollout and rollback. These tests do not establish the permissions of a particular live editor, provider account or pipeline. Verify those in a test project before production use.
