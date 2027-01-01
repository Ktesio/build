---
title: "Budgets and cost"
description: "The token budgets, what digest and ktb report count, spend caps for goal runs, and which numbers are tokens and which are USD."
weight: 42
extra:
  group: "guides"
---

Ktesio Build bounds what an agent reads, counts what each task spends, and stops an unattended run at a cap. Read this page to learn where each number comes from, and which unit it is in.

## Tokens and USD

Headless runs count tokens and use host-reported charges for USD caps. Separately, `ktb workflow progress TASK` shows a [current API price estimate](@/docs/workflow.md#estimate-model-use-from-current-prices) for measured usage on a focused outcome. Estimates cannot satisfy a USD cap.

| Where | Unit |
| --- | --- |
| `[budgets]`: context packs and tool replies | tokens |
| `ktb digest` | tokens |
| `ktb workflow progress TASK` | measured model usage and an API estimate in millionths of a dollar. Missing rates or incomplete counts leave the total unknown |
| `ktb report` | USD and tokens, per merged change |
| goal-run caps | USD with `--max-usd`, tokens with `--max-tokens` |

What a host reports decides what you get:

| Host | Tokens | USD |
| --- | --- | --- |
| Claude Code | reported by headless runs, and streamed while a call runs | yes |
| Codex | reported by `codex exec --json` | no |
| GitHub Copilot CLI | reported through `copilot -p --usage-output-file` | no. Copilot bills in premium requests |
| ZCode | read from `zcode -p --json` when it reports usage | no |
| OpenCode | read from the `step_finish` events of `opencode run --format json` | yes, from their `cost` |
| Gemini CLI | read from the JSON stream | when it includes `cost_usd` |
| Aider | read from the `Tokens:` line | when it includes a message cost |
| a custom `[run] cmd` | the stdout line `ktesio-usage: TOKENS [USD]` | when the line carries it |

A token count is every token the call moved: input, output, cache reads and cache writes.

These numbers come from headless runs. In a live session, a host doesn't report token use to its tools. When the host shows you the count, pass it on: `ktb verify TASK --tokens N` for a task, and `tokens` in the plan input for planning. Without it, `verify` stores an estimate for the attempt (8,000 tokens on `fast`, 25,000 on `balanced`, 60,000 on `deep`) and marks it as estimated. One case counts 0 instead: a passing `chore` whose change is records only, which is bookkeeping `ktb` wrote itself, such as counting a story done. For any other task that needed no model, pass `--tokens 0` (MCP `tokens: 0`).

## Token budgets

`[budgets]` in `ktesio.toml` sets how much an agent reads at a time:

| Key | Default | Limits |
| --- | --- | --- |
| `fast` | 4,000 tokens | the context pack for a task on the fast tier |
| `balanced` | 12,000 tokens | the context pack for a task on the balanced tier |
| `deep` | 30,000 tokens | the context pack for a task on the deep tier |
| `reply` | 2,000 tokens | one `recall` reply |

`ktb pack` cuts each pack to its tier's budget. [Context packs](@/docs/context.md#what-a-pack-contains) says what goes in first. `recall` cuts its reply to `reply` tokens and counts the records it left out in `more`.

Ktesio Build's own prompt cost has ceilings too, checked in CI by `crates/ktesio-cli/tests/budgets.rs`: each skill and agent file stays under 1,200 tokens, and the MCP tool schemas together stay under 1,500.

## What digest reports

`ktb digest` reports tokens, never USD. It covers the time since the last digest, or since `--since D`.

| Field | Holds |
| --- | --- |
| `cost` | one row per tier: `tier`, `tasks`, `first_try` and `tokens`. `tasks` counts verified attempts on that tier, and `first_try` the ones that passed first time |
| `planning_share` | planning tokens over all tokens. Planning tokens are what the host passed to `plan` as `tokens` |
| `wasted_share` | tokens spent on reverted slice commits or work built on rejected assumptions, over all tokens |
| `estimated` | true when any count is an estimate. The table in `text` then has an `Estimated` column |
| `estimated_tasks`, `estimated_tokens` | on each tier's row: how many of its attempts, and how many of its tokens, are estimates |

"All tokens" is the task tokens plus the planning tokens. An example of the section in `text`:

```text
**Cost** · 99,000 tokens in 6 tasks; planning 4%, rolled back 0%

| Tier     | Tasks | First try | Tokens | Estimated         |
| -------- | ----: | --------: | -----: | ----------------- |
| fast     |     3 |         3 | 24,000 | all               |
| balanced |     3 |         2 | 75,000 | 25,000 for 1 task |

Estimated: the tier's default figure, for tasks with no count reported.
```

`all` means every attempt on that tier is an estimate. When no count is an estimate, the column and the line under the table are left out.

The rest of the digest is in [Status, digest and settling](@/docs/status.md#digest).

### What counts as rolled back

- [Close a slice](@/docs/planning.md#back-out-what-a-slice-committed) with `ktb plan --close SLICE --revert SHA` to undo only the named commits. Repeat `--revert` for each one. The command refuses an unknown slice, unknown or ambiguous SHAs, commits outside the slice and commits already reverted. A refusal does not close the slice. Closing alone undoes nothing.
- [Reject an assumption](@/docs/verification.md#reject-and-revert) with `ktb reject ASM --revert` to undo every commit tagged with that assumption. Without `--revert`, the code stays but the tokens still count as wasted.

Both commands preserve the records in `.ktesio/` and group the changes they undo into one commit. If no commits cite the assumption, `reject` still writes a decision but makes no revert commit.

Both refuse to revert commits if you have uncommitted changes to tracked files or a revert, cherry-pick, merge or rebase in progress. Commit or stash changes and finish or abort the operation first. Neither command reverts merge commits or overwrites ignored files. If a conflict leaves a rejection decision on disk, follow the error's `git revert` command. Run the repo's checks after reverting.

## Spend caps

A goal run spends without anyone watching, so it needs a bound. `ktb run --intent` will not start without a cap:

```sh
ktb run --intent int-… --max-usd 20
ktb run --intent int-… --max-tokens 4000000
```

| Cap | Flag | Config | Works on |
| --- | --- | --- | --- |
| USD | `--max-usd N` | `[run] max_usd` | only when every call reports a price |
| tokens | `--max-tokens N` | `[run] max_tokens` | every host that reports usage |

A flag overrides the config value. With both caps set, the run stops at whichever is reached first.

> [!NOTE]
> Codex, Copilot and ZCode report tokens and no price. With only a USD cap, the run stops after the first call that reports no cost, because the cap can't be enforced. Use `--max-tokens` on those hosts.

### What is counted

Every call the run causes is metered in the run state:

- its own sessions, one per intent;
- each attempt of the `ktb run` those sessions start. The variable `KTESIO_GOAL_RUN` names the goal run, and a nested run refuses to start when it names no running goal run in this clone, or one whose `ktb` was killed;
- calls that were killed or timed out.

Each call is metered before it starts and settled with its tokens and cost when it ends. Claude Code streams its usage, so the cap sees a call's tokens while it runs. Other hosts report when the call ends.

### Reruns

The cap counts the spend of every run of that goal, so running the command again can't start the cap over. `--reset-spend` stops counting the earlier runs.

### Crashes and kills

A call that is killed before it can report stays open in the run state, and the goal run closes it as unmetered. Spend that was never reported can't be checked against a cap, so:

- a call that reported no usage at all stops the run, and later runs of that goal, until `--reset-spend`;
- a call that reported tokens and no cost does the same when the only cap is in USD.

A call whose host never started (its CLI is missing, say) is metered as zero, so it stops no later run: once the host is there, run the goal again.

A session you end at the cap with `kill` or `redo` reported no final usage of its own, so expect to pass `--reset-spend` on the next run.

A call another run of the goal still has open counts the same way: as closed, with whatever it reported so far. A goal run holds an OS lock on `.ktesio/cache/<run>.lock` while it runs. When `ktb` dies without settling a run (a crash, `kill -9`, a reboot), the next `ktb run` in the checkout, of a goal or a slice, or `ktb run --answer`, finds that lock free, marks the run `error` with no question left open, closes its spend rows and kills the process groups its pids file lists (on Windows, each listed process with its tree), where the id still names the process that was listed. Run from inside the session the dead run left, `ktb` can't end that session, so it leaves the run for the next `ktb run` outside it. `ktb status` asks nothing for such a run. A run started by an older `ktb`, which takes no lock, is left alone.

### At the cap

Nothing new starts once the metered spend reaches the cap. Tasks a nested run doesn't start because of the cap get the status `capped` and keep their work in the tree. A session that is already running keeps going while the run asks you to `keep`, `pause` or `kill` it. See [At the cap](@/docs/run.md#at-the-cap).

The reply's `cap` holds the limits. `spent` holds the spend across the goal's counted runs:

| Field | Holds |
| --- | --- |
| `tokens` | tokens metered |
| `usd` | USD metered |
| `usd_partial` | true when some call reported no cost |
| `unmetered` | true when some call reported no usage at all |

A plain `ktb run SLICE` has no cap. Its reply still totals `tokens` and `usd`, with `usd_partial` when some task's cost was not reported.

## Cost per merged change

`ktb report` shows what a merged change costs, release over release, in USD and in tokens.

- **What counts as a change:** a planned task whose commit is on `HEAD`.
- **Its cost:** every attempt it took, including the failed ones.
- **Releases:** git tags merged into `HEAD`, in creation order. Commits after the last tag are listed as `unreleased`.
- **Unmerged work:** planned tasks whose work never reached `HEAD` (stopped, rejected or on another branch) are counted separately, as `unmerged_tasks` and `unmerged_usd`.
- **Trend:** `falling`, `flat` or `rising`, comparing the last two rows. It compares USD per change when both rows have a price, and tokens per change otherwise. A change of less than 3% either way is `flat`.

The report reads this clone's own outcomes and finds a task by its commit id. A squash or rebase merge gives the work a new commit id, so that task moves to "unmerged". Read the report on the branch the tasks were committed on, or merge with a merge commit.

An example:

```text
release      changes  attempts  usd/change  tokens/change
v0.0.5            14        17     $0.412          48210
v0.0.6             9        10     $0.371          44050
unreleased         3         3     $0.290          39800
unmerged: 2 tasks, $0.310
cost per change is falling
```

A `*` after a USD figure means some attempts ran on a host that reports no price, so the figure is partial (`usd_partial`). Read the tokens column for those rows.

As JSON, each row of `releases` has `release`, `changes`, `attempts`, `usd`, `tokens`, `usd_per_change`, `tokens_per_change` and `usd_partial`.

The report counts the task runs. The planning session around them is reported by the host.
