---
title: "For agents"
description: "The nine MCP tools, the loop an agent follows, the plan input and the JSON replies."
weight: 64
extra:
  group: "reference"
---

This page is for a coding agent, or for someone writing a skill: the tools Ktesio Build gives you, the order to call them in, and the shape of what goes in and comes out.

Hosts start Ktesio Build as an MCP server over stdio (`ktb mcp`). The server has nine tools. Their schemas cost under 1,500 tokens in total, a limit `crates/ktesio-cli/tests/budgets.rs` holds. Each tool has a CLI command with the same name, which takes the same input and prints the same JSON. An agent with only a shell calls `ktb <tool> --json`. `plan` reads its input on stdin. Each call acts on the checkout of the client's first MCP root when the client offers roots, else on the folder the server started in: in a git worktree, see [Hosts](@/docs/hosts.md).

`verify` and `sync` share a worker thread. While either runs, `status`, `recall`, `pack` and `check` can answer. A read that needs the first index waits for that sync. Writes wait their turn. See [Hosts](@/docs/hosts.md) for request ordering and how to cancel a running check. [CLI](@/docs/cli.md) lists the flags of each command, and the commands that have no tool.

To install Ktesio Build for your user, follow [install.md](https://build.ktesio.dev/install.md). It is written for agents and ends with `ktb init` and `ktb doctor`.

## Tools

| Tool | Does |
| --- | --- |
| `status` | repo state: host, tier models, last sync, open assumptions and questions, findings, and `next`. It adds `skills` when the installed skills are behind this `ktb`, `review` on a branch with a slice (see [Review lenses](@/docs/verification.md#review-lenses)), and `stopped` when a run stopped a slice with work left (see [A stopped slice](@/docs/status.md#a-stopped-slice)). When git can't answer, `git` says why and how to fix it; nothing counts as cited or built then. A git that hangs makes `status` an error instead. When this checkout's run state can't be read, `run_state` says why: an open slice may be missing then. With `left: true`, also what's left (see [What's left](@/docs/status.md#what-s-left-and-what-s-next)) |
| `recall` | records by id, active records by kind, text search, or a walk over links from an id |
| `record` | writes a record and returns its id and path, and `inherited` when `supersedes` filled `ref`, `source` or `paths`. When you supersede a decision, the reply includes `built_on`. `commits` lists commits that touch the decision's paths and cite it. `path_only` counts commits that touch those paths without citing it. `tasks` lists unfinished tasks on those paths. Lists are bounded and `note` warns when one may be short. Assumptions need `confidence` (0–1) and `leash` |
| `sync` | updates the index from changed files and records |
| `pack` | the context for a task, cut to the tier budget. Call it before reading code |
| `plan` | tiers, run lines and parallel groups for a slice, and a policy for each call |
| `verify` | checks a task and commits it with trailers, then returns `next` |
| `check` | drift between records and code |
| `digest` | the one screen since the last digest. Given `accept` or `reject` and an assumption id, it settles that assumption |

When the cache can't be written (a full disk, a read-only checkout), `recall` with text, `pack`, `check` and `digest` still answer: `stale` in the reply says why the index is as last synced. See [When the cache can't be written](@/docs/search.md#when-the-cache-can-t-be-written).

`recall` cuts its reply to `[budgets] reply` tokens (2,000 by default). `pack` is cut to its tier's budget.

A reply that holds only part of what matched is a page. It has `total`, `more` (what comes after it) and a `page` note such as `1-20 of 45, next skip 20`. Call again with `skip` for the next page.

- `recall` with ids or `from` returns every record asked for, unless `limit` or the budget cuts it.
- `recall` by kind and `status` with `left` list 20 at a time.
- A `text` search has no fixed total. Its page says `1-10 of more matches, next skip 10` while more matched, and it pages through the best 1,000 matches. Every page of one search cuts the same order.

## The loop

Start with [controlled workflows](@/docs/workflow.md). In a managed project, inspect each task, obtain the scoped grant, then dispatch edits, verification and merges through the operator. Read verification receipts before retrying. Queue and reconcile milestones using the selected tracker. Hosts without enforcement can only plan and review.

### Legacy CLI loop

1. `pack` for the work, then `plan`.
2. If `card` is not empty: ask its questions with the host's question tool, else show it exactly as given and wait for the answers. Record each answer as a decision whose `subject` is that call's `subject`, then `plan` again with the same `slice`.
3. For a task with `needs_triage`, get a verdict and pass it back as `triage` with the same `slice`.
4. Run tasks by `group`, following each task's `run` and `with`. Then `verify` the task with `commit`, and follow `next`: `done`, `retry`, `escalate` (to `tier`) or `stop`.
5. When no one is there to answer, `ktb run <slice> --json` does step 4 headless. Its tasks come back already verified and committed. For a whole goal, `ktb run --intent <goal> --max-usd N` runs one such session per unfinished intent (see [Run a goal](@/docs/run.md#run-a-goal)).
6. Review the slice diff with the lenses in `status`'s `review`, the same from any checkout of the branch (on `main` or `master`, those of the last verify). Commit any fixes with `verify` on the slice's last task, in any checkout of the branch. `message` sets the commit message when the fix deserves its own words. Records written after the last task (decisions, lessons) are committed the same way.
7. To merge another branch in, run `git merge --no-commit BRANCH` between tasks, resolve any conflicts, then `verify` with task `merge` and `commit` (see [Merges](@/docs/verification.md#merges)).
8. Finish with `digest`, with `peek: true`.

The `ktb-build` skill encodes this loop for each host.

## Plan input

```json
{
  "intent": "int-0ke8et",
  "slice": "",
  "tasks": [
    {"id": "fees", "goal": "Add transfer fees", "files": ["src/pay/ledger.rs"],
     "check": "cargo test fees", "kind": "feature", "acs": ["ac1"]},
    {"goal": "Show the fee on the receipt", "files": ["src/pay/receipt.rs"],
     "check": "cargo test receipt", "depends": ["fees"]}
  ],
  "calls": [
    {"text": "Who pays the fee: sender or receiver?", "confidence": 0.4, "direction": true,
     "recommend": "sender", "options": ["sender", "receiver"], "depends": [0], "tags": ["money"]}
  ],
  "triage": [{"task": 0, "tier": "deep", "effort": "high", "kind": "feature"}],
  "tokens": 1200
}
```

- **`intent`:** a record id, or empty. Record the intent first if it doesn't exist yet. Free text here is refused, and the refusal holds the `ktb record intent --title '...' < /dev/null` command that records it; plan again with the id it prints. On a re-plan it defaults to the slice's intent.
- **`slice`:** empty for a new plan, or the id from a previous plan to re-plan it. Tasks keep their ids: see [Re-planning](@/docs/planning.md#re-planning). With no `tasks` or `calls`, the slice is re-planned as it stands: send `{"slice": "slc-…", "triage": [...]}` for triage verdicts, or the slice alone after answering a card.
- **`amend`:** with `slice`, `tasks` holds only the changes. `{"slice": "slc-…", "amend": true, "tasks": [{"id": "tsk-…", "check": "cargo test fees::rounding"}]}` changes that one check. A field left out or empty stays as it was, so clearing one takes a full re-plan.
- **`close`:** with `slice` and nothing else, `{"slice": "slc-…", "close": true}` drops the slice's unfinished tasks, keeps the done ones and closes it. The reply has `status: "closed"` and the dropped ids in `dropped`. On the command line: `ktb plan --close slc-…`.
- **`id`:** optional. A name of your choice that `depends` can use. On a re-plan, the `tsk-` id of the task this one continues. The reply always carries the real `tsk-` ids.
- **`depends`:** earlier tasks, each by 0-based position or by `id`. In a call, `depends` lists the tasks that build on that call. Empty means all of them. `triage[].task` takes a position or an id too.
- **`acs`:** the plan intent's acceptance ids that the task satisfies, as `ac1` or `<intent-id>#ac1`. They are stored bare. `plan` refuses an id that names another intent, because the commit would claim this intent's check. Plan that task under its own intent, or, if the work was built before, mark the intent done with `ktb record intent --supersedes ID --state done`.
- **`check`:** a command that proves the task done. `plan` reads it and never runs it: see [Checks are vetted](@/docs/planning.md#checks-are-vetted-not-run). Pass the JSON from a file or a quoted heredoc (`<<'EOF'`), so your shell leaves the check as you wrote it.
- **`direction`:** `true` when the call changes scope or user-facing behaviour, else `false`. `plan` refuses any other value, a word such as `"ux"` included.
- **`kind`:** a short task kind, such as `feature`, `fix`, `test`, `refactor`, `docs` or `rename`. It's inferred from the goal when it's empty. Use `docs` for a change to docs or comments only: it's sized by its file count alone. Use `check` for a task that only runs checks and changes nothing: verify marks it done without a commit.
- **`risk`:** optional boolean. True requests a verdict for this task and sets a balanced minimum. It stays with the task across amendments and re-plans.
- **`match`:** optional. Literal text that the files to change contain. With it, `files` can list folders, and the task is sized by the files under them that hold the text: `{"goal": "Rewrite the HACR citations in comments", "files": ["src", "tests"], "match": "HACR-", "kind": "docs"}`. Without it, a folder counts as one file of unknown size.
- **`tokens`:** the tokens spent planning so far, when the host reports them.

Unknown fields are rejected, and the error names the rule that was broken.

## Plan output

- **`slice`:** the slice id.
- **`tasks[]`:** each with `id`, `goal`, `kind`, `tier`, `model`, `effort`, `run` (`subagent`, `exec` or `inline`), `with` (the agent name or command), `group`, `status` (on a re-plan, when the task isn't waiting to run: `done` or `failed`), `needs_triage`, `assumptions`, `decisions`, `tags` and `why`.
- **`calls[]`:** each with `text`, `policy` (`assume`, `probe`, `ask` or `settled`), `cost`, `leash`, `id` (the record written for it, or the decision that settles it), `subject` (on asks) and `why`.
- **`card`:** the questions for the person, rendered so the model never formats them. It's absent when there's nothing to ask.
- **Open questions** stay attached to the slice and block dependent tasks. Supply context, a recommendation and why the choice matters now. See [the card](@/docs/planning.md#the-card).
- **`warn`:** checks that look broken, each as `task N: check …`. Fix them with `amend` before running. It's absent when there is nothing to warn about. One doubt is a check that runs part of a vitest, jest or pytest suite whose config sets a coverage threshold with coverage on: the part run falls under the threshold though its tests pass, so the warning names the config and the flag that turns coverage off for one run (`--coverage.enabled=false`, `--coverage=false`, `--no-cov`). The config is looked for where the runner starts: the repo root, a `cd` dir, or `--dir`, `--root`, `--rootDir`, `-C` or `--prefix`; `--config` or `-c` names it outright. A test folder counts as the whole suite, and a workspace filter such as `pnpm --filter web` isn't followed. `warn` also carries lines about the slice itself. It names each teammate learned file plan skipped, as `team file <path> skipped: <why>` (or `team folder … skipped` for the folder): fix or delete that file, not a check. See [Teams](@/docs/routing.md#teams). The reply to `close` on a slice stranded by an intent rewrite says that no `slice-closed` move was written: see [Close a slice](@/docs/planning.md#close-a-slice). Any plan or close says when a status move could not be written, or when the slice could not be carried to its intent's new id.
- **`dropped`:** the ids of unfinished tasks this call removed: the ones a re-plan left out, or all of them after `close`. It's absent when there are none.
- **`status`:** `closed` in the reply to `close`. It's absent otherwise.
- **`moved`:** in a repo whose `[[status]]` table has moves, the intents this call moved to another status. It's absent otherwise. See [What shows the statuses](@/docs/statuses.md#what-shows-the-statuses).
- **`slice_intent`:** `{from, to}`, the old and the new intent id, when a status change (a move or `--state`) gave the slice's intent a new id and the slice followed it. It's absent otherwise. See [Moves](@/docs/statuses.md#moves). An intent rewritten with another body is not followed: see [Change direction mid-build](@/docs/planning.md#change-direction-mid-build).
- **`commits`:** in the reply to `close`, the slice's commits on HEAD (those with its `Ktesio-Slice:` trailer), newest first, each `{sha, subject, task}`. It reverts nothing. Backing commits out is `ktb plan --close SLICE --revert SHA` on the command line only; the reply then has `reverted`, the full shas, newest first.

## Verify output

Pass `tokens` with what the host reported for the task, or 0 when the task needed no model. Left out, the task gets its tier's estimate: see [What digest reports](@/docs/budgets.md#what-digest-reports).

- `pass`
- `ran[]`: each with `cmd`, `ok` and `ms`, and `timeout: true` on a check stopped at the timeout before it finished. The MCP tool's schema does not list a timeout, but a call that passes `"timeout": N` (seconds above 0) gets it as `--timeout N` does. To change it for every call, set `KTESIO_VERIFY_TIMEOUT_S` in the server's environment and restart it
- `failure`: the failed command, its failure lines (at most 40) and, when lines were left out, the path of the full log
- in each `ran[]` entry, also: `why` it ran (`the task's check`, `[verify] commands`, a rule, a coverage floor, a control, or found in the build files), and on a failed check `failed` (the tests its output names as failing) and `infra: true` when the machine failed, not the code
- `flags`: things to look at that aren't failures, such as untracked files left out of the commit, a `warn` control that failed (the commit names it as `Ktesio-Warn`), or `[verify]` commands not run because no change is under their paths
- `left_out`: changes in the tree that aren't the task's, so its commit leaves them out: files its `files` don't cover, records its slice didn't write, untracked files from before the slice. `git add` one that is the task's work and verify again. A record is the slice's when it links the slice's intent (or an older id of it that a status move replaced), a task or an assumption, or has a path under the task's files; a slice review's fix to a file no done task names needs `git add` too. With `--commit`, a tracked file among them (not a record, and not one a task in its parallel group names) holds the commit: `pass` is false, `next` is `pause`, and `failure` says how to go on. See [What a commit holds](@/docs/verification.md#what-a-commit-holds).
- `sha`: the commit
- `index_error`: set only when the commit landed and updating `.ktesio/cache/index.db` after it failed. `pass` and `sha` stand. An `index:` error is the search index, which `ktb sync` retries, unless it says a newer `ktb` made the index: then run `ktb update`, or `ktb sync --full` to stay on this one ([Two versions on one cache](@/docs/search.md#two-versions-on-one-cache)); a `state:` error means the run state for this verify was not stored; for a planned task, verifying it again with nothing left to commit marks it done from its commit's `Ktesio-Task:` trailer
- `outcome`: the row id, 0 when nothing was counted
- `review`: `lenses` and `when` (`task` or `slice`). `ux` and `copy` are among them only when a UI file changed outside its comments. See [Review lenses](@/docs/verification.md#review-lenses).
- `next`
- `tier`: set on escalate
- `moved`: in a repo whose `[[status]]` table has moves, the intents this verify moved to another status. See [What shows the statuses](@/docs/statuses.md#what-shows-the-statuses)
- `slice_intent`: `{from, to}`, the old and the new intent id, when a status change (a move or `--state`) gave the slice's intent a new id and the slice followed it. See [Moves](@/docs/statuses.md#moves)
- `ms`

## Exit codes

A command exits 0 when it worked, 1 when a check failed, 2 on a usage error (the message says what to change) and 3 on an environment problem (run `ktb doctor`). [CLI](@/docs/cli.md#exit-codes) has the table.

## Controlled work

Use [the workflow guide](@/docs/workflow.md) before writes. Choose a [work item destination](@/docs/work-items.md), including none. After a timeout, [inspect verification](@/docs/verification-recovery.md) before retrying.
