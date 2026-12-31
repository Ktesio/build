---
title: "Status, digest and settling"
description: "How to find the next step, read what a build left behind, settle its assumptions and check records for drift."
weight: 44
extra:
  group: "guides"
---

`ktb status` says what to do next at any point. After a build, `ktb digest` shows what was built and what is left for you to settle. Read this page when you come back to a repo, or at the end of a slice.

| Command | Use it to |
| --- | --- |
| `ktb status` | get the one next step |
| `ktb status --left` | also list what's left |
| `ktb digest` | read what was built since the last digest |
| `ktb accept ASM`, `ktb reject ASM` | settle an assumption |
| `ktb check` | find drift between records and code |

## What's left and what's next

`ktb status` (MCP `status`) always answers with `next`: one `action`, the `cmd` for it and `why`. `ktb status --left` (`status {left: true}`) also lists what's left.

An example `next`:

```json
{
  "action": "resume the open slice",
  "cmd": "ktb run slc-4k2m9p",
  "why": "2 planned task(s) for int-0ke8et; if that work is done or dropped, `ktb plan --close slc-4k2m9p`"
}
```

Status reads local records, tracked working files and commit trailers. A citation shows which check a test covers. It does not prove that the test passed.

For an intent with an open or stopped slice, `acs` can already say `2/2` while `uncommitted` lists the checks cited only in the working tree or index. Those citations cannot complete the intent or unblock a dependent until committed. During a planned verify, `left.slice.verifying` lists running task IDs and `next` suggests checking status again. After failure the pending citations stay visible. A successful `verify --commit` publishes the evidence. Explicit done statuses still apply. Without an unfinished plan, status keeps counting citations in tracked working files.

A call costs no tokens. The usual scan uses at most two Git processes on `main` or `master`. Another branch also reads `review`. When an intent with an unfinished plan has citations, status also checks them against `HEAD` once across the open slices.

Matches in tracked files are cached in `.ktesio/cache/scan` under each file's blob id from the git index, so a call greps only the files changed since the last one. With none changed, it reads the index instead of running `git grep`. The scans of a commit or of the index that `sync` and `verify` run for status moves read the same cache: a `git ls-tree` names the blobs. Since git decides per path whether a file is binary, a cached blob serves them only at the path where the index holds it, so moved files are grepped. They add a blob only when the index holds it at that path, never one from an old commit. A repo whose attributes set a `filter`, `working-tree-encoding` or `ident` greps commits in full, since its files can differ from their blobs. Deleting the cache only makes the next call slower.

The reply also carries the host, the tier models, the last sync and the counts of open assumptions and questions. On a branch whose commits hold a slice, it carries `review`: that slice, its tasks and the lenses to review it with, read from commit trailers (see [Review lenses](@/docs/verification.md#the-slice-s-lenses-from-any-checkout)). [For agents](@/docs/agents.md#tools) lists the fields.

### How next is chosen

`next` is the first of these that applies:

1. Answer a goal run's open cap question (`ktb run --answer ...`). This comes from this clone's run state.
2. Fix invalid record files (`ktb check`).
3. Wait for an active verification, otherwise resume the newest open slice that still has tasks to run, planned or failed with another attempt to go (`ktb run <slice>`). This comes from this clone's run state too. Its `why` names `ktb plan --close <slice>` for when that work is done or dropped. When the host's CLI refused ktb's flags on that slice, it is `ktb doctor` instead, and `why` quotes the CLI.
4. In a repo with `[[status]]`: map the status tags it does not define (`ktb record intent --map-status`). See [Status rules](@/docs/statuses.md#renaming-old-tags).
5. Build the first unfinished intent whose dependencies are done, preferring one already started (`/ktb-build <id>`).
6. Untangle unfinished intents that wait on each other, when their `depends_on` links form a cycle.
7. Once every intent is done or on hold: answer open questions, then settle assumptions, then shape the next goal. `why` says how many are on hold (held, in a repo with `[[status]]`).

A slice whose intent was rewritten with another body is stranded: its checks were the old body's, so it is not carried to the live intent. Instead of step 3, `next` is `ktb plan --close <slice>`, and `why` names the slice, the superseded intent and the live one (and another intent that supersedes it too, after a split), to close it or plan the live one, or says the live one is already done or on hold. A stranded slice is named even when its remaining tasks are all stopped or failed, with none planned. Closing it fires no `slice-closed` move, nor does verifying its last task, and `ktb plan` refuses to re-plan it under another intent: close it and plan the live one. An intent restated by status only still resumes its slice.

[Change direction mid-build](@/docs/planning.md#change-direction-mid-build) has the steps. The `ktb-pivot` skill walks them.

Build order walks each goal's `depends_on` links in order, parts before the goal.

A repo with no intents, such as a brownfield repo right after `ktb init`, gets `ktb import` when it has a BMAD or SpecKit source, and otherwise `ktb-shape "what's left"`.

In a sparse checkout that leaves `.ktesio` out, the records are in git but not on disk, so no command sees them. `next` is then the command that adds them, with the hosts' folders that are left out too, such as `git sparse-checkout add .ktesio .agents .claude`. Run it in the folder that holds `ktesio.toml`. The first command after it indexes the repo again, since git removes the cache with the folder.

When verification stops a task in an open slice, `next` can point to `ktb verify TASK --status`. Read the receipt and [request a bounded repair](@/docs/verification-recovery.md#when-an-attempt-stops). A stopped task alone does not put its slice back in the runnable list.

### A stopped slice

A run that ends without finishing its slice marks it stopped: you pressed Ctrl-C, it got SIGTERM, a task gave up or waits on an assumption. `next` does not offer such a slice, since you may have meant to stop it. While it still has a task to run, `status` names it in `stopped`, with the commands that go on with it and drop it:

```text
stopped   slc-… stopped with 2 task(s) left for int-…; `ktb run slc-…` goes on with it, `ktb plan --close slc-…` drops it
```

Only the slice a run in this checkout stopped last is named, for a week. A slice whose run ended on a host failure or a SIGHUP stays open, so `next` resumes it.

## Intent states

An intent's state comes from two things: its `acN` checks, with the tracked tests that cite them as `<intent-id>#acN`, and its own status tag, which says what its source tracker or a person said of it. The tag is read through its status's flags: the built-in `done`, `on-hold` and `in-progress` below, or the flags of the statuses your repo defines in [Status rules](@/docs/statuses.md).

| State | When |
| --- | --- |
| `done` | every check is cited (by a test, or by a commit's `Ktesio-Checks:` trailer) and every intent it depends on is done. Without checks: a commit carries its `Ktesio-Intent:` trailer, or, for a goal, all its parts are done. Or its status is `done` (flag `done`) |
| `held` | not done and its status is `on-hold` (flag `next = false`). It is never `next`, nor is an intent that waits on it. `left` lists held intents last and counts them in `held` |
| `doing` | some checks are cited, a commit carries it, a part is done, or its status is `in-progress` (flag `active`) |
| `todo` | none of that yet |

`ktb import` writes those tags from the tracker. [Commit trailers](@/docs/verification.md#commit-trailers) says where the trailers come from.

### Change an intent's state

To change a status tag, restate the intent:

```sh
ktb record intent --supersedes int-… --state on-hold
```

`--state` takes `open`, `in-progress`, `on-hold` or `done`, or the names and aliases of the statuses your repo defines. An id that was restated already resolves to its live intent. The command writes the same intent (title, body, links, paths, ref, source and other tags) with that status tag, under a new id. On an imported intent it adds the tag `state-by-hand`, so a re-import keeps the state (see [A state set by hand](@/docs/migrate.md#a-state-set-by-hand)). The body's own status lines (`Status: open`, `**Status:** backlog`, `**Status**: …`) take the new state, so the record does not contradict itself. The whole value is replaced, including a note after the old word. It reads no body from stdin, and its reply says so: to give the intent another body, record it again with `--supersedes`, `--title`, its tags and the body on stdin. A tool call does the same by recording the intent again with `supersedes` and the tag.

A restated intent is the same intent. While its body is unchanged but for its status lines, the tests and trailers that cite the old id still count for it, and a `depends_on` link to the old id follows to it, so a goal keeps its part. A rewrite with another body starts from nothing.

Three things to know:

- The restated intent is dated today, so it builds after older ones.
- Holding a goal does not hold its parts. Hold the parts.
- When an imported intent's document changes, the next import supersedes the restated record with the tracker's status.

To drop an intent, supersede it with a decision that says why.

## Evidence in sibling worktrees

Run `ktb status --left --worktrees` to see which missing criteria on this page have citations on another checked-out local branch. The CLI adds `worktrees` to the JSON reply. Each row gives the branch, commit, criteria and a `verified` flag. The current branch keeps its counts and next step. Merge gates use only the current branch.

For a project in a subdirectory, the command looks in the same subdirectory of each sibling. It ignores personal blame exclusions and grep colors. It reads committed lines at each sibling tip and reports the last commit that touched each matching line. It skips commits reachable from this checkout, removed worktrees, detached heads and the usual excluded paths. A commit message alone supplies no citation. The command never checks out a branch or fetches objects. Git read failures appear in `worktree_warnings`.

A verified commit has a task trailer and a matching passing outcome for that exact commit in the sibling cache. That describes the commit. It does not prove that every cited criterion passed a separate test. An absent, unreadable or busy cache can leave a reference unverified. The command never creates or updates the sibling cache.

## What status --left lists

`left` lists the unfinished intents in build order, 20 at a time. `total` counts them all. When some are left out, `more` counts those after the list and `page` says which are shown, such as `1-20 of 45, next skip 20`. `ktb status --left --skip 20` (MCP `status` with `left: true, skip: 20`) lists the next 20. `done` counts the finished intents and `held` the ones on hold. Each intent has:

| Field | Holds |
| --- | --- |
| `state` | `todo`, `doing` or `held` |
| `status` | its status, in a repo with `[[status]]` |
| `acs` | cited checks over all checks, such as `1/3` |
| `missing` | the checks no tracked test cites yet |
| `uncommitted` | locally cited checks awaiting a commit for an open slice |
| `parts` | for a goal: parts done over all parts |
| `waits` | the unfinished intents it waits on |

`left` also names the open slice under `left.slice`: its `id` and `intent`, its `planned`, `stopped`, `failed` (when there are any), `done` and `unfinished` task counts and, for a stranded one, `stranded: true` and the `live` intent. Only one slice is named: the newest open one that has tasks to run or is stranded. So an older stranded slice shows once the newer ones are done or closed. The text form prints the planned, done and unfinished counts and a `stranded: <old> was rewritten as <live>` line.

`left` also lists the release files the repo lacks (README, LICENSE, CHANGELOG, CI) and a BMAD or SpecKit source to import.

It then reports what the tree itself shows, from tracked files. This is what a repo without records can still tell you:

| Signal | Matches |
| --- | --- |
| `marker` | `TODO`, `FIXME`, `XXX`, `HACK`, `todo!(`, `unimplemented!(` |
| `skipped-test` | `#[ignore]`, `@pytest.mark.skip`, `@unittest.skip`, `@Disabled`, `@Ignore`, `it.skip(`, `describe.skip(`, `test.skip(`, `xit(`, `xdescribe(`, `t.Skip(` |
| `unchecked` | `- [ ]` items in Markdown, except in templates |

Markers and skipped tests count in code only: docs folders, Markdown and text files, changelogs, READMEs and man pages are left out. Each signal has a count and up to five locations. `.ktesio/` and the installed skill folders are not scanned. A match under a path or glob you list in `[index] skip` is not counted, though a test there still counts for the checks it cites; the index's built-in skips (`vendor/`, `node_modules/`, dot folders, `.min.js` and the like) do not apply to signals.

## Digest

`ktb digest` (MCP `digest`) is the one screen to read after a build. It covers the time since the last digest, or a week when there is none.

| Section | Shows |
| --- | --- |
| Built | the commits that carry a `Ktesio-Task` trailer, 10 at most. Free-text commits have none, so they are not listed |
| Assumptions | each open assumption, with its confidence, how much of its leash is used and how many commits are built on it. The most used come first, 10 at most |
| Drift | what `ktb check` finds in its default scope. See [Check for drift](#check-for-drift) |
| Open questions | the `question` records waiting for a person, 5 at most |
| To learn from | failed attempts: tasks that needed a retry, an escalation or a stop, grouped by kind, tier and what failed. If a Node summary precedes a failing suite, digest skips zero failures and prefers the later assertion. It skips npm banners and command echoes. An error can include a project-relative source location. Grouping keys are limited to 200 characters. Common credential markers hide the diagnostic. Treat command output and saved logs as sensitive. The `ktb-learn` skill turns them into lessons or controls |
| Cost | tokens per tier, with the planning and rolled-back shares. See [What digest reports](@/docs/budgets.md#what-digest-reports) |
| Suggested actions | what to do next, 5 at most |

The text is Markdown, the same in a terminal and in the `text` field of the JSON reply. Each section opens with a bold line that holds its count, then a table. The columns are padded to one width, so the tables read in a terminal as they are. A section with nothing in it is left out. The first line is always there: it says the period.

An example (ids are examples):

```text
**Built** · 2 commits in the last week

| Commit    | Subject                     |
| --------- | --------------------------- |
| `106172c` | Show the fee on the receipt |
| `bff5285` | Add transfer fees           |

**Assumptions** · 1 to settle: accept or reject it

| Assumption   | Says                           | Confidence | Leash used | Commits |
| ------------ | ------------------------------ | ---------: | ---------: | ------: |
| `asm-z4exhh` | Fees are charged to the sender |        60% |        2/2 |       2 |

**Drift** · 2 records cover files that changed. Are they still true?

| Changed file        | Record       | Says                              |
| ------------------- | ------------ | --------------------------------- |
| `src/pay/ledger.rs` | `dec-p977bj` | Fees round half up to whole cents |
|                     | `dec-w089rw` | The ledger posts in minor units   |

**Cost** · 50,000 tokens in 2 tasks; planning 0%, rolled back 0%

| Tier | Tasks | First try | Tokens |
| ---- | ----: | --------: | -----: |
| fast |     2 |         2 | 50,000 |

**Suggested actions**

1. Settle `asm-z4exhh`: its leash is spent (2/2), so tasks built on it pause. `ktb accept asm-z4exhh` if it holds, `ktb reject asm-z4exhh --note "why"` if not (`--revert` undoes its 2 commits).
2. Run the `ktb-check` skill on the 2 records over changed files: it confirms each one that still holds (`ktb check --confirm <id>`) and supersedes each that does not (`ktb record <kind> --title "…" --supersedes <id>`).
```

How the tables are filled:

- **Cells.** Ids, paths and commands are in backticks. A commit subject over 72 characters, or a record title over 56, is cut on a clause or a whole phrase and ends in `…`. The JSON fields hold the full text.
- **Drift.** `stale` and `ref-changed` findings share one table, grouped by the files that changed: a file shows once, with the records over it below. A record over several changed files shows the first and `+N more`. Other findings get a second table with their kind, errors first. The tables show 8 records and 5 other findings.
- **Cut lists.** A list cut short ends with a line such as `… 27 more:` and the command that lists the rest: a `git log` for commits, `ktb recall --kind assumption` or `--kind question`, `ktb check` for drift.

Suggested actions are worked out from the digest alone, in this order:

| When the digest holds | It suggests |
| --- | --- |
| an assumption whose leash is spent | `ktb accept` or `ktb reject` for it, since tasks built on it pause |
| drift | the `ktb-check` skill, with `ktb check --confirm` and `ktb record ... --supersedes` |
| open questions | recording each answer as a decision that supersedes the question |
| failed attempts to learn from | the `ktb-learn` skill |
| open assumptions, none with a spent leash | `ktb accept` or `ktb reject` when you know |
| 10% or more of the tokens rolled back | settling assumptions sooner, or a lower `[guard] leash` |
| more than 50% of the tokens spent planning | `ktb report` |

With none of these, one line says nothing needs you and names `ktb status`.

Two flags:

- `--since D` sets the start, as `YYYY-MM-DD` or Unix seconds.
- `--peek` shows the digest without moving the "last digest" mark, so the next digest covers the same commits.

## Accept or reject an assumption

An assumption is a call the guard let the model make without asking. Each one has a leash, and when the leash is spent `verify` pauses the tasks that build on it. Settle it either way:

```sh
ktb accept asm-… --note "confirmed with finance"
ktb reject asm-… --note "fees are charged to the receiver"
```

- **`ktb accept ASM`** turns the assumption into a decision with the same title, links, paths, tags and subject. The decision supersedes the assumption.
- **`ktb reject ASM`** writes a "Rejected:" decision with the reason and the assumption's links, tags and subject, but no paths: it records what was tried, not how the code is, so no later change makes it `stale`. It lists the commits built on the assumption. With `--revert`, it reverts their code in one commit and keeps every record. [Reject and revert](@/docs/verification.md#reject-and-revert) has the steps.

`--note T` goes at the top of the decision's body. Both replies carry the decision's `id` and `path` and the `commits` built on the assumption. With `--revert`, the reject's reply also has `reverted: true`. An assumption that is already settled can't be settled again.

Through MCP, `digest` settles too: pass `accept` or `reject` with the assumption id, and `note` and `revert` as needed. The `ktb-digest` skill shows the digest and asks you about the assumptions closest to their leash.

[The leash](@/docs/planning.md#the-leash) explains how an assumption gets its leash.

## Check for drift

`ktb check` (MCP `check`) finds records that no longer match the repo. It writes nothing.

```sh
ktb check          # records over the files you have changed, plus the whole-repo checks
ktb check --all    # every record against git history
```

The default scope covers records whose `paths` match files changed since `HEAD`, plus the checks that are cheap for the whole repo: invalid files, broken links, contradictions, dropped and changed sources, and spent leashes. `--all` also compares every record with the commits made after it was written. Use it before a release or after a big merge.

An example:

```text
warn  stale         dec-azbncm (Hand-rolled synchronous MCP server with one worker thread for verify and sync) covers changed code: crates/ktesio-mcp/src/lib.rs; is it still true? If so: `ktb check --confirm dec-azbncm`
ok · 212 records · 1 finding(s) · 41 ms
```

A finding is an `error` or a `warn`. `ktb check` exits 1 when any finding is an error. [Drift](@/docs/records.md#drift) lists every finding kind and what to do about it, and the `ktb-check` skill works through them with you.

## Pending work

`open.questions` counts outstanding plan choices as well as question records. Re-plan the named slice to recover the batch. When configured, `work_items` shows the destination, pending count and last confirmed sync. Use [the queue](@/docs/work-items.md) to inspect outstanding events.
