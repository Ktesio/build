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

Both answers are worked out on every call from committed data: records, tracked tests and commit trailers. So every clone gives the same answer. Two steps of `next` also read this clone's run state: an open cap question and an open slice. A call costs no tokens and at most two `git` processes.

Matches in tracked files are cached in `.ktesio/cache/scan` under each file's blob id from the git index, so a call greps only the files changed since the last one. With none changed, it reads the index instead of running `git grep`. The cache never changes an answer. Deleting it only makes the next call slower.

The reply also carries the host, the tier models, the last sync and the counts of open assumptions and questions. [For agents](@/docs/agents.md#tools) lists the fields.

### How next is chosen

`next` is the first of these that applies:

1. Answer a goal run's open cap question (`ktb run --answer ...`). This comes from this clone's run state.
2. Fix invalid record files (`ktb check`).
3. Resume the newest open slice that still has planned tasks (`ktb run <slice>`). This comes from this clone's run state too. Its `why` names `ktb plan --close <slice>` for when that work is done or dropped.
4. Build the first unfinished intent whose dependencies are done, preferring one already started (`/ktb-build <id>`).
5. Untangle unfinished intents that wait on each other, when their `depends_on` links form a cycle.
6. Once every intent is done or on hold: answer open questions, then settle assumptions, then shape the next goal. `why` says how many are on hold.

Build order walks each goal's `depends_on` links in order, parts before the goal.

A repo with no intents, such as a brownfield repo right after `ktb init`, gets `ktb import` when it has a BMAD or SpecKit source, and otherwise `ktb-shape "what's left"`.

## Intent states

An intent's state comes from two things: its `acN` checks, with the tracked tests that cite them as `<intent-id>#acN`, and its own status tag, which says what its source tracker or a person said of it.

| State | When |
| --- | --- |
| `done` | every check is cited (by a test, or by a commit's `Ktesio-Checks:` trailer) and every intent it depends on is done. Without checks: a commit carries its `Ktesio-Intent:` trailer, or, for a goal, all its parts are done. Or it is tagged `status-done` |
| `held` | not done and tagged `status-on-hold`. It is never `next`, nor is an intent that waits on it. `left` lists held intents last and counts them in `held` |
| `doing` | some checks are cited, a commit carries it, a part is done, or it is tagged `status-in-progress` |
| `todo` | none of that yet |

`ktb import` writes those tags from the tracker. [Commit trailers](@/docs/verification.md#commit-trailers) says where the trailers come from.

### Change an intent's state

To change a status tag, restate the intent:

```sh
ktb record intent --supersedes int-… --state on-hold
```

`--state` takes `open`, `in-progress`, `on-hold` or `done`. The command writes the same intent (title, body, links, paths, ref, source and other tags) with that status tag, under a new id. The body's own status lines (`Status: open`, `**Status:** backlog`, `**Status**: …`) take the new state, so the record does not contradict itself. The whole value is replaced, including a note after the old word. It reads no body from stdin, and its reply says so: to give the intent another body, record it again with `--supersedes`, `--title`, its tags and the body on stdin. A tool call does the same by recording the intent again with `supersedes` and the tag.

A restated intent is the same intent. While its body is unchanged but for its status lines, the tests and trailers that cite the old id still count for it, and a `depends_on` link to the old id follows to it, so a goal keeps its part. A rewrite with another body starts from nothing.

Three things to know:

- The restated intent is dated today, so it builds after older ones.
- Holding a goal does not hold its parts. Hold the parts.
- When an imported intent's document changes, the next import supersedes the restated record with the tracker's status.

To drop an intent, supersede it with a decision that says why.

## What status --left lists

`left` lists the unfinished intents in build order, 20 at a time. `total` counts them all. When some are left out, `more` counts those after the list and `page` says which are shown, such as `1-20 of 45, next skip 20`. `ktb status --left --skip 20` (MCP `status` with `left: true, skip: 20`) lists the next 20. `done` counts the finished intents and `held` the ones on hold. Each intent has:

| Field | Holds |
| --- | --- |
| `state` | `todo`, `doing` or `held` |
| `acs` | cited checks over all checks, such as `1/3` |
| `missing` | the checks no tracked test cites yet |
| `parts` | for a goal: parts done over all parts |
| `waits` | the unfinished intents it waits on |

`left` also names the open slice, the release files the repo lacks (README, LICENSE, CHANGELOG, CI) and a BMAD or SpecKit source to import.

It then reports what the tree itself shows, from tracked files. This is what a repo without records can still tell you:

| Signal | Matches |
| --- | --- |
| `marker` | `TODO`, `FIXME`, `XXX`, `HACK`, `todo!(`, `unimplemented!(` |
| `skipped-test` | `#[ignore]`, `@pytest.mark.skip`, `@unittest.skip`, `@Disabled`, `@Ignore`, `it.skip(`, `describe.skip(`, `test.skip(`, `xit(`, `xdescribe(`, `t.Skip(` |
| `unchecked` | `- [ ]` items in Markdown, except in templates |

Markers and skipped tests count in code only: docs folders, Markdown and text files, changelogs, READMEs and man pages are left out. Each signal has a count and up to five locations. `.ktesio/` and the installed skill folders are not scanned.

## Digest

`ktb digest` (MCP `digest`) is the one screen to read after a build. It covers the time since the last digest, or a week when there is none.

| Section | Shows |
| --- | --- |
| Built | the commits that carry a `Ktesio-Task` trailer |
| Assumptions to settle | each open assumption, with its confidence, how much of its leash is used and how many commits are built on it. The most used come first |
| Drift | what `ktb check` finds in its default scope. See [Check for drift](#check-for-drift) |
| Open questions | the `question` records waiting for a person |
| To learn from | failures that repeat: tasks that needed a retry, an escalation or a stop, grouped by kind, tier and what failed. The `ktb-learn` skill turns them into lessons or controls |
| Cost by tier | tokens per tier, with the planning and rolled-back shares. See [What digest reports](@/docs/budgets.md#what-digest-reports) |

An example:

```text
Built: 2 commit(s)
  3f2a9c1 feat: add transfer fees
  8b04e7d feat: show the fee on the receipt
Assumptions to settle (accept or reject):
  asm-7q1x0d Fees are charged to the sender (conf 0.6, leash 2/2, 2 commit(s))
Cost by tier (estimates):
  balanced  2 task(s), 2 first try, 50000 tokens
  planning 0%, rolled back 0%
```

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
- **`ktb reject ASM`** writes a "Rejected:" decision with the reason, and lists the commits built on the assumption. With `--revert`, it reverts their code in one commit and keeps every record. [Reject and revert](@/docs/verification.md#reject-and-revert) has the steps.

`--note T` goes at the top of the decision's body. Both replies carry the decision's `id` and `path` and the `commits` built on the assumption. An assumption that is already settled can't be settled again.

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
warn  stale         dec-06c2yb (Hand-rolled synchronous MCP server, not rmcp) covers changed code: crates/ktesio-mcp/src/lib.rs; is it still true?
ok · 212 records · 1 finding(s) · 41 ms
```

A finding is an `error` or a `warn`. `ktb check` exits 1 when any finding is an error. [Drift](@/docs/records.md#drift) lists every finding kind and what to do about it, and the `ktb-check` skill works through them with you.
