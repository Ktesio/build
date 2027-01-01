---
title: "Planning and the guard"
description: "What plan takes and returns, how to re-plan, amend or close a slice, how to change direction mid-build, and how the guard picks what to ask you."
weight: 26
extra:
  group: "concepts"
---

`ktb plan` (MCP `plan`) turns a description of the work into a run plan, and decides which open choices need a person. Read this page when you write plan input by hand, when a plan is refused, or when you want to know why you were asked a question.

The model only describes: the tasks, and the calls it would otherwise make without asking. `plan` decides the rest in code, with no model call.

## What plan takes and returns

`plan` reads JSON on stdin, or from `--file F`. The full shape, field by field, is in [Plan input](@/docs/agents.md#plan-input) and [Plan output](@/docs/agents.md#plan-output). In short:

| You give | Plan returns |
| --- | --- |
| `intent`: the record the work delivers | `slice`: the id of this slice of work |
| `tasks`: each with a goal, its `files`, a `check` command, a `kind` and the acceptance ids (`acs`) it meets | for each task: `tier`, `model`, `effort`, how to `run` it, its parallel `group` and `why` |
| `calls`: each choice the model would make without asking, with its `confidence` | for each call: a `policy` (`assume`, `probe`, `ask` or `settled`), its `cost` and its `leash` |
| | `card`: the questions for you, already formatted |
| | `warn`: checks that look broken, and teammate learned files it skipped |

For a risky task, add `"risk": true` to that task in `tasks`. For example, a sign-in flow in a new directory can lack any scoped decision. This flag asks for the task’s own triage verdict even if the planner has seen the same kind before. The task runs at balanced or higher. Check `needs_triage` and reply with `triage` on the same slice. The flag stays with the task ID across amendments and re-plans. A changed goal, check or file list needs a new verdict. Ordinary tasks need no flag.

The tier comes from [routing](@/docs/routing.md). The policy comes from [the guard](#the-guard-the-cost-of-being-wrong).

## Parallel groups and the walking skeleton

Each task gets a `group` number. Groups run in order, and tasks in one group can run together.

- The first task is the walking skeleton: the thinnest end-to-end version of the change. It runs first and alone, in group 0.
- A task runs after every task it `depends` on.
- Two tasks that name the same file never share a group.

So after the skeleton, tasks that share no files and no dependencies run side by side. Parallel groups apply when the host dispatches subagents in a live session. By default, `ktb run` runs tasks one at a time in group order. [Headless runs](@/docs/run.md#run-a-slice) can use `--parallel` when no outcome is in focus.

## Checks are vetted, not run

A check is meant to fail until its task is done, and it can be slow, so `plan` only reads it. It refuses the plan, and writes nothing, when a check:

- doesn't parse (`sh -n`), for example because the shell ate a quote on the way in;
- runs a script from outside the repo, such as one in a scratch folder. Nobody else who runs `verify` has that file.

Softer doubts come back in `warn`, once, and don't block:

- an option left with an empty value (`--exclude-dir=`);
- an empty argument (`""`);
- a variable that isn't set where checks run;
- a command that isn't on `PATH`;
- another file from outside the repo;
- an absolute path into this clone;
- a check that runs part of a vitest, jest or pytest suite whose config sets a coverage threshold with coverage on: a partial run falls under the threshold though its tests pass. [Plan output](@/docs/agents.md#plan-output) has the flags that turn coverage off for one run.

Fix a warned check with [amend](#amend-one-task) before you run the slice. A check that a re-plan leaves unchanged isn't vetted again.

> [!TIP]
> Pass the plan JSON from a file or a quoted heredoc (`<<'EOF'`), so your shell leaves each check as you wrote it.

## Re-planning

Pass the returned `slice` to `plan` again to re-plan it, for example after you answer the card or pass triage verdicts. Planning the same tasks again without `slice` re-plans the open slice instead of copying it.

A re-plan continues the slice's tasks. A task that carries the `id` of an earlier one, or has its goal, keeps that id.

| Earlier task was | After the re-plan |
| --- | --- |
| done | it stays done and is not changed |
| failed | it keeps its attempts and its tier |
| changed, stopped or skipped | it starts over |
| left out of the new plan | it is dropped, unless it is done. The reply names it in `dropped` |

A slice keeps its intent on a re-plan. When a status change gave that intent a new id (a [move](@/docs/statuses.md#moves) or a `--state` restatement), the slice follows it, and the reply says so in `slice_intent`. When the intent was rewritten with another body, the slice is stranded: its tasks were planned for the old body's checks. A re-plan that names another intent is refused, and one that names none still plans for the old intent. Close the slice and plan the intent that replaced it. See [Change direction mid-build](#change-direction-mid-build).

## Amend one task

To change one task, send `slice`, `amend: true` and only that task, with its `id` and the fields to change:

```json
{"slice": "slc-…", "amend": true, "tasks": [{"id": "tsk-…", "check": "cargo test fees::rounding"}]}
```

Every other task stays as it is. A field left out or empty keeps its value, so clearing a field takes a full re-plan. A task without an `id` is added at the end. A done task can't be amended. Add a task for the change instead.

When you amend files, a generated assumption that is still an untouched, untracked draft follows the combined files of the tasks that use it. Shared ledgers still stay out. If the record is staged, published on any local ref, edited, referenced by another record, used in an attempt or its origin cannot be checked, read `warn` and review the named record. Preserve its history by superseding it with the corrected scope or settling the question in a decision.

## Close a slice

A slice is open while it has work left. It is done when its last task is verified, and a re-plan that adds a task opens it again.

To give up on what is left, close it:

```sh
ktb plan --close slc-…
```

As plan input, that is `{"slice": "slc-…", "close": true}`. Closing drops the unfinished tasks, keeps the done ones and their commits, and returns `status: "closed"` with the dropped ids in `dropped`. `ktb status` stops offering a slice that is done or closed.

Closing a slice stranded by an intent rewrite (see [What's left and what's next](@/docs/status.md#what-s-left-and-what-s-next)) fires no `slice-closed` move, and verifying its last task fires none either: the slice did not build the live intent. The close says so in `warn`.

Run state written by `ktb` 0.0.4 or earlier can hold a planned or failed copy of a task next to the task itself, left by a re-plan. `status` doesn't count such copies, and the first command that writes run state removes them. Beside a done task the copies go. Otherwise the one tried most stays.

### Back out what a slice committed

Closing also lists the slice's commits: every commit on HEAD whose message has the trailer `Ktesio-Slice: slc-…`, newest first, in `commits` as `{sha, subject, task}` (`task` is empty when the commit has no `Ktesio-Task:` trailer). This works on an open, a done or an already closed slice, over MCP as well, and it reverts nothing. A commit made by `--revert` (it carries `Ktesio-Reverted:`) is not listed, and neither is a commit such a trailer already names.

The list and `--revert` read the commits of the branch you are on, each by the last paragraph of its message. On a branch squash-merged into `main`, a squash commit holds the trailers of many tasks and is not read as the slice's, so list and revert before the squash merge.

To back out some of them, name them on the command line:

```sh
ktb plan --close slc-… --revert SHA --revert SHA
```

`--revert` takes a full sha or a unique prefix. It reverts exactly the commits named, newest first, in one commit with the trailers `Ktesio-Slice:` and `Ktesio-Reverted:`, and leaves `.ktesio/` exactly as it is at HEAD: a record a reverted commit deleted stays deleted, one it added stays, and no untracked file under `.ktesio/` goes into the commit. Their outcomes count as wasted in `digest`. The reply has the full shas in `reverted`. It is CLI only: the MCP `plan` tool has no field for it.

The command refuses, and leaves the tree, the index and HEAD as they were, when the slice is not known to this checkout, when a sha is unknown, ambiguous, not one of the slice's commits or already reverted (the error names the commit that reverted it), when a tracked file has uncommitted changes, when a revert, cherry-pick, merge or rebase is in progress, when a named commit is a merge (revert it by hand with `-m`), when a named commit touches an ignored local file that the revert would overwrite, when the revert conflicts, when the commits change nothing outside `.ktesio/`, or when a hook refuses the commit or it outlasts `[verify] commit_timeout_s`. The error carries git's first line, or names the setting. A refused revert does not close the slice. If the revert commit is made and a later step fails (counting the outcomes as wasted, the index sync, the close), the error says `reverted in <sha>, but <step> failed`.

The "already reverted" tracking reads `Ktesio-Reverted:` trailers on the branch, so rewriting history after a revert (a rebase or a cherry-pick that drops or rewords the trailer) loses it. Reverting a ktb revert commit by hand leaves its original commits hidden from the list.

A clean revert can still break the build, since later work may rely on what it removed. Run `ktb verify` or the repo's checks after it. A commit that only partly holds is better fixed forward in a task of the next slice.

## Change direction mid-build

Sometimes you change direction after work was planned or committed: you want it built another way. Records are never edited. You supersede the ones that changed, re-plan or close the open slice, and revert only the commits you name.

An assumption that turned out wrong is not a change of direction. Reject it with `ktb reject ASM`, and add `--revert` to undo the commits built on it. See [Reject and revert](@/docs/verification.md#reject-and-revert).

The `ktb-pivot` skill walks these steps in your agent. It asks you, in one message, only what it can't tell: which intent or decisions change, and whether the slice's finished work still holds. Before a revert, it shows the slice's commits and asks which ones to revert. With nobody there to answer, it reverts nothing. Each step maps to commands you can run yourself:

1. **Read where things stand.** `ktb status --left` names the newest open slice, and says when a rewritten intent left it stranded. [How next is chosen](@/docs/status.md#how-next-is-chosen) says when `next` is the command that closes it. `ktb recall --text "<topic>"` finds the intent and the decisions the change touches.
2. **Supersede what changed.** To change what the intent asks for, record it again: `ktb record intent --supersedes ID` with `--title`, its tags and the new body, checks included, on stdin. To change only its status, pass `--state S` and no body. For each decision that no longer holds, run `ktb record decision --supersedes ID`. The reply's `built_on` lists the commits and the unfinished tasks built on the old decision. See [Superseding](@/docs/records.md#superseding).
3. **Re-plan or close the open slice.** Which one depends on how the intent changed:

   - **Another status only** (a [move](@/docs/statuses.md#moves), or `--state`): the slice follows the intent to its new id. Carry on with it, and [re-plan](#re-planning) it or [amend](#amend-one-task) its tasks if the work changed.
   - **Another body:** the slice is stranded, because its tasks were planned for the old body's checks. [Close it](#close-a-slice) with `ktb plan --close SLICE`, then plan the intent that replaced it.
4. **Revert only the commits you name.** `ktb plan --close SLICE` lists the slice's commits and reverts none. Add `--revert SHA` for each commit to back out, then run the repo's checks before you plan again. When only part of a commit is wrong, don't revert it: fix that part forward in a task of the next slice. See [Back out what a slice committed](#back-out-what-a-slice-committed).
5. **Build the new intent.** Run `ktb-build` on it.

## Goals are planned part by part

A goal is an intent whose `depends_on` links name its parts. For a goal with unfinished parts, `plan` refuses tasks and names the next part to plan. Commits and checks then name that part, and `status` can count it.

`ktb-shape` only shapes a goal into intents. Building is `ktb-build`, one part at a time, or `ktb run --intent` for the whole goal. See [Run a goal](@/docs/run.md#run-a-goal).

## The guard: the cost of being wrong

A model that asks about everything stalls the work, and one that asks about nothing guesses on things that are expensive to undo. The guard scores each call in code and picks a policy. The model's own sense of importance is not used.

Each call is scored on three things:

- **Reversibility:** does it touch a schema, data, money, auth, a public API, a contract or dependencies? The guard reads this from the call's tags, the tags on its files and the words in its text.
- **Direction:** does it change scope or user-facing behaviour? Set `direction: true` on the call. The guard also reads it from the text.
- **Fan-out:** how many tasks build on it? Three or more counts. A call with an empty `depends` gates every task.

A call that trips any of the three is costly. Otherwise it is cheap.

### Policies

The cost and the call's `confidence` set the policy. A confidence of 0.7 or more counts as confident.

| Policy | When | What happens |
| --- | --- | --- |
| `assume` | confident | plan records an assumption with a leash, and the tasks build on it |
| `probe` | unsure and cheap | the model reads the code, the graph and past decisions first |
| `ask` | explicit direction or risk, unsure and costly, user-facing copy, or a tag in `[guard] always_ask` | the call goes on the card |
| `settled` | an active decision or contract already answers it | plan cites that record, and nothing is asked |

Two details:

- A confident, costly call that more tasks in this slice build on than its leash allows is asked instead of assumed. The run would pause on it anyway, and asking with the other questions is cheaper.
- For explicit directions, risks and calls with a subject, settlement requires an active matching subject in scope. For other calls, a call is `settled` when an active record's `subject` is named in the call's text, or when the record covers the call's files and shares at least half of its words.

### The leash

Each assumed call is recorded as an `assumption` with a leash: the number of tasks that may build on it before you accept or reject it.

| Call | Leash |
| --- | --- |
| costly | `[guard] leash`, 2 by default |
| cheap | 50 |

The assumption's `paths` are the files of the tasks that build on it, so `ktb check` calls it `stale` when that code changes. Shared files that every slice appends to are left out: changelogs and release notes by name (`CHANGELOG`, `CHANGES`, `HISTORY`, `NEWS`, `RELEASES`, `RELEASE-NOTES`), anything under `.ktesio/`, and the paths in [`[check] shared`](@/docs/configuration.md#check). When only such files are left, the assumption has no `paths`.

When the leash is spent, `verify` pauses only the tasks that build on that assumption. Other branches keep going. Settle it with `ktb accept` or `ktb reject`, as described in [Status, digest and settling](@/docs/status.md#accept-or-reject-an-assumption).

### The card

Asks reach you as one card with lettered options, so you answer once per slice. `plan` renders the card. The host shows it exactly as given.

All open choices appear together, grouped by topic with remaining counts. Give each call a clear `context`, `recommend` and `why_now`. The same question can gate several tasks. Missing answers pause those tasks across restarts. Re-plan the same slice after recording answers. An explicit direction change or risk requires an answer even at high confidence.

Send a triage verdict with the original task ID and any nested calls, for example `{"slice":"slc-4k2m9p","triage":[{"task":"tsk-aaaaaa","tier":"balanced","effort":"medium","kind":"fix","calls":[{"text":"Keep guest checkout?","direction":true,"risk":false,"recommend":"Keep guest checkout"}]}]}`. Empty calls work too. Calls default to that task.

For a partial reply, record only the subjects the user answered. Run `ktb status` and re-plan that same slice. If one of two decisions was answered, the card shows `2 total · 1 answered · 1 remaining` and displays the open question. The settled answer still counts after reconnecting. An unanswered recommendation cannot approve a change.

An example card follows.

```text
Before I build (slc-4k2m9p), 1 question:
1 total · 0 answered · 1 remaining
[Plan] 1 of 1 · 0 left after this
   The checkout flow is waiting on the fee policy.
1. Who pays the fee: sender or receiver?
   a) sender (recommended)
   b) receiver
   Why now: The payment API needs the payer before implementation.
   why it matters: hard to undo (money); a direction call (scope or user-facing behaviour)
Reply with letters ("1a 2b"), or "ok" for every recommended answer.
```

A call's `recommend` must be one of its `options`, word for word, when it gives options; `plan` refuses the call otherwise, naming it, and writes nothing. Options are trimmed and empty ones dropped, and `recommend` is compared trimmed. The check covers every call, assumed ones too, since they record their `recommend`. The card lists the recommended option first, as `a)`. A call with a `recommend` and no `options` shows the recommendation as its one option.

Each ask returns a `subject`. Record the answer as a decision with that subject, then plan again with the same `slice`. The next plan counts the call as `settled`. A second feature reuses the first one's choices this way, without being told.

With nobody there to answer, keep the choices open. Recommendations and unattended records cannot grant approval.
