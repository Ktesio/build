---
title: "Routing and learning"
description: "How a task gets its tier, how it runs on your host, what happens when it fails, and how routing learns from outcomes."
weight: 24
aliases: ["/docs/learning/"]
extra:
  group: "concepts"
---

Ktesio Build runs each task on the cheapest tier that passes reliably: `fast`, `balanced` or `deep`. Read this page when a task lands on a tier you didn't expect, or before you change `[tiers]` in `ktesio.toml`.

`plan` picks the tier in code from signals it can count, so routing needs no model call. Each task in the plan reply carries `tier`, `model`, `effort` and `why`. `why` lists the signals that counted.

## How a task gets its tier

`plan` adds up a score from the files the task touches and from its kind.

| Signal | Score |
| --- | --- |
| 6 or more files | +2 |
| 3 to 5 files, or fewer files with 3,000 or more lines in them | +1 |
| 12 or more modules outside the change use the touched files, and the task may change what they use | +2 |
| 4 to 11 such modules, on the same condition | +1 |
| an active contract covers a touched file | +1 |
| fewer than half of the touched code files have a test | +1 |
| the task kind is `migration` | +2 |
| the task kind is `refactor` and it touches 3 or more files | +1 |
| the task kind is `rename`, `docs`, `test` or `chore` | -1 |

A score of 0 or less is `fast`. A score of 1 to 3 is `balanced`. A score of 4 or more is `deep`.

How the signals are counted:

- **Files and lines:** the files named exactly, and the whole length of each as indexed, or as the working tree has it for a named file the index doesn't hold (a new file, a record under `.ktesio/`). With `match`, the files under the listed folders that hold that text. The plan can't know how much of a file a task changes, so the file count sets the size: long files make a task `medium` at most, and only from 3,000 lines.
- **Dependents:** modules outside the change that use a touched file, each counted once. They score only when the task may change what they use: a `refactor`, `rename` or `migration` task, or one tagged `public-api` or `schema` (by `[guard] risk` or by a record whose `paths` cover its files, as for [risk tags](#risk-tags-set-a-floor)). For any other kind, `why` gives the count and says it wasn't scored.
- **Tests:** a code file has a test when a test file's path contains its file stem. A Rust file always counts, because its unit tests live in the file. A `test` task skips this signal.
- **Kind:** the `kind` the plan gives, or one inferred from the goal text. See [Plan input](@/docs/agents.md#plan-input).

A `docs` task changes only docs or comments, so nothing that depends on the code can see it. It is scored by its file count alone: +2 from 30 files, +1 from 6, and no dependents, contract or test signal.

Outcomes override this score. See [How routing learns](#how-routing-learns).

### Risk tags set a floor

The tags `security`, `auth`, `money`, `payment`, `migration`, `public-api`, `schema` and `data` keep a task on `balanced` or `deep`, whatever the score or the history says. A task gets its tags from two places: the `[guard] risk` path rules in `ktesio.toml`, and the active records whose `paths` cover its files. A task the plan calls `docs` or `chore` takes its floor from the `[guard] risk` rules alone: the tags of records that share a path with it still show in `tags`, and `why` says they leave its floor alone. [Risk tags](@/docs/records.md#risk-tags) lists what else these tags change.

### A folder is a scope, not a size

A sweep that lists `src/` doesn't touch every file in it. Give `match` the literal text the files to change contain, and the task is sized by those files alone. Without `match`, or when no file in scope holds the text, a folder or glob counts as one file of unknown size.

`why` says which case applied. Example lines:

```text
sized by match: 2 of 4 files in scope hold it
match is in none of the 4 files in scope: not sized
12 files in the listed folders are not sized: name the files or give `match`
```

### Triage near a boundary

A task marked `risk: true` always needs its own verdict, even if the kind has a learned tier. It has a balanced minimum. A verdict cannot lower a higher learned or escalated tier. The task keeps its review while its goal, files and check stay the same.

If a replan changes the task or its routing while a worker or a check runs, verification rejects the old result and leaves the work in the checkout. Inspect the new plan and verify again. If a commit is already being written, wait for it to finish before retrying the replan.

Most tasks never reach a model for routing. An unflagged task goes to the `ktb-triage` agent only when nothing is learned for its kind, no task of its kind was triaged in this checkout, and one of these holds:

- its score is the first one past a tier boundary (a score of 1 or 4);
- it is vague: a goal of fewer than five words with no files;
- its size is unknown: it lists a folder or glob that nothing narrows.

The plan reply marks such a task `needs_triage`. The host dispatches `ktb-triage`, which picks a tier, an effort and a task kind. Pass the verdict back to `plan` as `triage` with the same `slice`. The verdict sets the tier and effort of that task only, and re-plans keep it while the task's goal, files and check stay the same, unless the task has escalated since or its kind has a learned tier. A later task of the same kind isn't sent to triage again, but keeps the tier its own signals give. Its `why` names the task that was triaged, for example `not triaged: tsk-…, also chore, was; tier from this task's own signals`.

## How each task runs on the host

Each tier maps to a model and an effort in `[tiers.<host>]`. See [Configuration](@/docs/configuration.md). The plan reply's `run` and `with` say how to start the task:

| `run` | When | `with` |
| --- | --- | --- |
| `subagent` | the host is Claude Code | the tier agent: `ktb-fast`, `ktb-balanced` or `ktb-deep` |
| `exec` | the host is Codex and the profile for this tier matches the task's model and effort | `codex exec --profile ktb-<tier>`, with the task prompt on stdin |
| `inline` | any other case | empty. The session does the task itself, after `pack` with the task id and its tier |

For Codex, `plan` checks the profile in `$CODEX_HOME` (normally `~/.codex`) on each plan and amendment, including any effort set by triage. Without a match, the session runs the task inline. A headless [`ktb run`](@/docs/run.md) can still pass the tier settings directly.

Tasks carry a `group`. In a live session, a host that can dispatch subagents in parallel starts the tasks of one group together. By default, `ktb run` runs them headless, one at a time in group order. See [when `--parallel` applies](@/docs/run.md#run-a-slice). [Parallel groups](@/docs/planning.md#parallel-groups-and-the-walking-skeleton) says how groups are formed.

What each host supports is in [What each host can do](@/docs/hosts.md#what-each-host-can-do), and `ktb doctor` shows it for your machine.

## Escalation

When `verify` fails a task, the reply's `next` says what to do:

1. **`retry`:** run it again on the same tier, with the failure in the prompt.
2. **`escalate`:** run it one tier up. The reply's `tier` names that tier.
3. **`stop`:** stop this branch only. Tasks that don't depend on it carry on.

So a task gets at most three attempts: two on its own tier and one a tier up. Three cases shorten that:

- A task on `deep` has no tier above it, so its second failure stops the branch.
- A stuck headless attempt skips the same-tier retry and escalates. An attempt is stuck when it times out or changes no file for `[run] stall_s` seconds.
- A check that no attempt can fix, such as one that needs a tool that isn't installed, stops at once. See [When a check fails](@/docs/verification.md#when-a-check-fails).

A headless attempt whose host failed, such as an outage or a spent quota, is not a failed attempt. It isn't verified and records no outcome, so it never counts against a tier. `ktb run` stops there. See [When an attempt goes wrong](@/docs/run.md#when-an-attempt-goes-wrong).

`ktb run` follows the same steps without a person. See [Headless and goal runs](@/docs/run.md).

## How routing learns

Every verified attempt is stored as an outcome: task kind, tier, pass, first try, tokens, cost, time and model. When planning, the router reads this clone's last 20 outcomes for each task kind and tier, plus the counts your teammates shared. A recent window follows model changes instead of averaging over all time.

- **A reliable tier wins:** a tier is reliable for a kind when the kind passed first try there at least 4 times in 5, with 3 or more samples. The task goes to the cheapest reliable tier when that is cheaper than the scored one, or when the scored tier has 3 or more samples and isn't reliable. That can move a kind down two tiers, or up past a tier that keeps failing.
- **Moving up:** when no tier is reliable and the kind passes first try less than half the time on its tier, with 3 or more samples, it moves up one tier.
- **Trying a cheaper tier:** about one task in ten runs one tier lower, to check whether that tier is now enough. It never goes below the floor. `why` prints this as `probing one tier down`.
- **Floors:** risk tags keep a floor of `balanced`, whatever the history says.

Once a kind has a learned tier, its unflagged tasks are no longer sent to triage. Re-planning drops the stored effort override even if the tier stays the same. For example, if triage chose `balanced` with high effort and the learned tier is also `balanced`, `ktb run` uses the effort configured for `balanced`.

Until a kind has outcomes, `why` says so, for example `no feature outcomes recorded yet`. Commits made without `verify` teach the router nothing. Run state belongs to one checkout, so a new worktree or clone starts with no outcomes of its own: share them as in [Teams](#teams).

`why` shows what the router learned. Example lines:

```text
no feature outcomes recorded yet
learned: docs passes first try at fast
learned: feature often fails at fast
probing one tier down
```

Some runs of `verify` add no outcome, so they don't skew these numbers: re-verifying a done task, committing follow-up fixes to it, concluding a merge, a task paused on a spent leash or a stopped git operation, and a commit held over changes it would leave out.

## Teams

Outcomes live in each clone's run state, which is not committed. Teams share them through git, with no server: `ktb share` writes `.ktesio/learned/<member>.toml`. With `[team] share = true` in `ktesio.toml`, every task commit refreshes the file too.

The file holds one row per task kind and tier: the number of outcomes, the first-try passes, the tokens and the USD. It holds no task text and no names, and the member id is random. Commit it like code. `plan` reads every other member's file, so a teammate's runs teach your router. A file it can't trust (a link, a FIFO, over 256 KiB, unparsable, or a count over 1,000,000) is skipped and named in `warn`, and so is the folder when it is a link. A skip line repeats at most 120 characters of the file's name or parse error.

See [Work as a team](@/docs/teams.md) for the rest of the team setup.
