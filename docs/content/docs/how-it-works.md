---
title: "How it works"
description: "A tour of the four steps (plan, guard, run, settle), with a link to the page that covers each."
weight: 12
extra:
  group: "start"
---

This page follows one unit of work from the first plan to the last settled assumption. Read it once for the shape, then follow the links for the detail.

A unit of work, such as a feature, a fix or a refactor, goes through four steps:

1. **Plan:** the host model describes the tasks and the calls it would make. A call is a choice the work depends on. Ktesio Build picks each task's tier and decides the rest.
2. **Guard:** each call is assumed, probed or asked, depending on what it costs to get it wrong.
3. **Run:** each task runs on its tier, is verified and is committed.
4. **Settle:** you accept or reject its assumptions and fix drift.

The `ktb-build` skill walks a host through these steps. Each step maps to commands you can run yourself: `plan`, `run` and `verify`, then `digest`, `accept`, `reject` and `check`. The guard is part of `plan`.

## Plan

`ktb plan` (MCP `plan`) takes a slice of work: tasks with their files, a check command and acceptance ids, plus the calls the model would otherwise make without asking. `plan` decides everything else in code, with no model call:

- **A tier for each task**, `fast`, `balanced` or `deep`, from how many files it touches, the modules that use them when it may change what they use, contracts, test coverage, the task kind and risk tags. Past outcomes override the heuristics. See [Routing and learning](@/docs/routing.md).
- **How each task runs on this host**, and which tasks can run side by side.
- **A policy for each call**, described in the next section.

`plan` reads each check and never runs it. It refuses a plan whose check can't work. Pass the returned `slice` back to re-plan, to amend one task or to close the slice. [Planning and the guard](@/docs/planning.md) covers each of these, and the input shape is in [For agents](@/docs/agents.md#plan-input).

When you change direction mid-build, the `ktb-pivot` skill supersedes the records that changed, re-plans or closes the open slice, and reverts only the commits you name. See [Change direction mid-build](@/docs/planning.md#change-direction-mid-build).

## Guard: the cost of being wrong

Each call is scored on three things: whether it is hard to undo, whether it changes scope or user-facing behaviour, and how many tasks build on it. The score and the model's confidence set a policy:

| Policy | What happens |
| --- | --- |
| `assume` | the call is recorded as an assumption with a leash: the number of tasks that may build on it before you settle it |
| `probe` | the model reads the code first |
| `ask` | the call goes on one card for you, grouped by topic with remaining counts |
| `settled` | an active decision already answers it, and plan cites that decision |

Record each answer as a decision, and the next plan counts the call as `settled`. A second feature reuses the first one's choices this way. See [The guard](@/docs/planning.md#the-guard-the-cost-of-being-wrong).

## Run

Each task runs on its tier, in your live session or headless, and is verified before it is committed.

### Verify

`ktb verify TASK` runs the task's own check, then the repo's tests, type checks and lint, then the per-path rules and the `control` records in scope.

- **On a pass** with `--commit`, it makes one commit for the task. The commit holds only that task's changes and carries `Ktesio-Task`, `Ktesio-Slice`, `Ktesio-Intent`, `Ktesio-Assumption` and `Ktesio-Review` trailers. A free-text commit carries only the ones it can fill.
- **On a fail**, it answers `retry`, then `escalate` one tier, then `stop` for that branch only.

Every reply names the review lenses for the change. To merge another branch in, run `git merge --no-commit BRANCH`, then `ktb verify merge --commit`. See [Verification and review](@/docs/verification.md).

### Run headless

`ktb run SLICE` drives a planned slice with nobody at the keyboard. For each task, in group order and one at a time, it:

1. builds the prompt from the task and its context pack, in code;
2. runs the task on its tier through the host's CLI;
3. reads back the token use and, where the host reports it, the cost;
4. calls `verify` with `--commit`.

A failed attempt retries once on the same tier, then escalates one tier, then stops that branch and skips its dependents. A host failure, such as an outage or a spent quota, is not a failed attempt: it records no outcome, leaves the task and its slice to run again and stops the run. A headless session may not install software outside the repo: Claude Code and Copilot run with deny rules, and Codex runs in its sandbox. See [Headless and goal runs](@/docs/run.md).

### Run a goal

`ktb run --intent GOAL --max-usd N` (or `--max-tokens N`) builds a goal unattended. Each unfinished intent under the goal gets one fresh headless session, so context never piles up across intents. That session packs, plans the work and pauses tasks that need an answer.

The run stops when the goal is done, when nothing left can be built, or at the cap. It will not start without a cap, and the cap counts the spend of every run of that goal. See [Run a goal](@/docs/run.md#run-a-goal) for the run and [Spend caps](@/docs/budgets.md#spend-caps) for how spend is counted.

#### At the cap

When the metered spend reaches the cap while a session runs, the session keeps running and the run asks what to do. Answer with `ktb run --answer keep`, `pause` or `kill` from any shell. With no answer within `[run] cap_wait_s` (30 minutes by default), the session is paused. See [At the cap](@/docs/run.md#at-the-cap).

## Settle

A build leaves assumptions to settle and, over time, records that no longer match the code.

### Settle and check

- **`ktb digest`** is the one screen to read after a build: commits built, assumptions to settle, drift, open questions and tokens by tier.
- **`ktb accept ASM`** turns an assumption into a decision.
- **`ktb reject ASM`** writes a "Rejected:" decision with the reason and lists the commits built on the assumption. With `--revert`, it reverts their code in one commit and keeps every record.
- **`ktb check`** finds drift between records and code.

See [Status, digest and settling](@/docs/status.md). The finding kinds `check` reports are listed under [Drift](@/docs/records.md#drift).

### What's left and what's next

`ktb status` always answers with `next`: one `action`, the `cmd` for it and `why`. `ktb status --left` also lists the unfinished intents and what the tree itself shows, such as `TODO` markers and skipped tests. Both are worked out on every call and cost no tokens.

An intent is `done`, `held`, `doing` or `todo`. The state comes from its acceptance checks, the tests and commits that cite them, and its status tag. See [What's left and what's next](@/docs/status.md#what-s-left-and-what-s-next).

## Import from BMAD or SpecKit

`ktb import` turns BMAD and SpecKit documents into records. Specs, PRDs, epics and stories become intents with their acceptance checks. Architecture notes and ADRs become decisions. Open clarifications become questions.

Each record keeps its `source`, so a re-import skips what it already has and supersedes what changed. Import never deletes a document. `--cleanup` removes only the framework's scaffolding. See [Migrate from BMAD or SpecKit](@/docs/migrate.md).
