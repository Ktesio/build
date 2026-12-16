---
title: "Status rules"
description: "Define your own intent statuses in ktesio.toml: what each flag does to next, goal runs and the done count, how built work is read, and how to rename old tags."
weight: 45
extra:
  group: "guides"
---

An intent carries one status as its `status-<name>` tag. By default there are four: `open`, `in-progress`, `on-hold` and `done`. A repo whose team tracks more steps, such as Backlog, Ready for Dev, In Progress, Review, Merged, Deployed and Done, lists its own statuses in `ktesio.toml`. Read this page before you define them, and when you want to know why `next` offered, or skipped, an intent.

## What a status is

Each `[[status]]` table in `ktesio.toml` defines one status. Their order is the column order that `status` and `digest` show.

```toml
[[status]]
name = "in-progress"          # the tag (status-in-progress) and the word --state takes
label = "In Progress"         # optional; default: the name
description = "Being built"   # optional
aliases = ["wip"]             # optional: other words --state and --map-status accept
active = true                 # flags, below
on = { built = "review" }     # moves, below
```

- `name` uses `a-z`, `0-9` and inner dashes. Two statuses can't share a name, and no alias may repeat a name or another alias. Aliases are compared in lower case, with spaces and underscores read as dashes.
- A word that marks a dropped record (`dropped`, `superseded`, `cancelled` and the like) can't be a name or an alias: such an intent is superseded by a decision that says why.
- The tag is always the name: an intent tagged `status-wip` is not read, even though `wip` is an alias. `--map-status` renames such tags.
- `ktb` reads a tag only when it names a defined status. An undefined tag counts as no tag. In a repo with `[[status]]`, `status` lists it under `undefined`, `next` asks you to map it, and `check` warns about it. A dropped mark such as `status-superseded` is not counted there: `check` names it as `dropped`.

With no `[[status]]`, the repo has the built-in four, and everything works as it did before statuses could be defined:

| Status | Flags |
| --- | --- |
| `open` | none |
| `in-progress` | `active` |
| `on-hold` | `next = false` |
| `done` | `done` |

A repo that defines `[[status]]` gets only the statuses it lists. To keep one of the four, list it.

## Flags

| Flag | Default | Effect |
| --- | --- | --- |
| `done` | `false` | Finished. It is never `next`, its dependents may start, and it counts in `done`. |
| `active` | `false` | Being worked on. `next` resumes it before starting another intent. |
| `next` | `true` | `false`: `next` never offers it, nor an intent that waits on it, and a goal run stops at it. `status` shows it as `held`. |

A status with no flags is waiting work: `next` may start it. A `done` status can't also be `active` or `next = false`.

**How `next` chooses.** It looks at the unfinished intents whose dependencies are finished and whose status is neither `done` nor `next = false`, in build order. It resumes the first one that is started: in an `active` status, with a commit that carries it, with a cited check, or with a finished dependency. If none is started, it starts the first one. [What's left and what's next](@/docs/status.md#what-s-left-and-what-s-next) lists what comes before building in `next`.

## Events

A ktb command sees an event happen. The events are only what ktb sees today, from data it already has:

| Event | Happens when | Seen by | The move goes into |
| --- | --- | --- | --- |
| `planned` | `ktb plan` opens a new slice for the intent (not a re-plan) | `plan` | the tree; the next `verify --commit` of a task of that intent carries it |
| `committed` | a commit carries `Ktesio-Intent: <id>` (or an id in its restate chain) | `verify --commit`, `sync` | that commit, for `verify`; the tree, for `sync` |
| `checks-cited` | every `acN` is cited by a tracked test or a `Ktesio-Checks:` trailer. Never for an intent with no checks | `verify --commit`, `sync` | as above |
| `built` | the built rule below becomes true | `verify --commit`, `sync` | as above |
| `deps-done` | the intent has `depends_on` and finds every one finished: in a `done` status, or built. Never for an intent with none | `verify --commit`, `sync`, `record --state` | as above; the tree, for `record --state` |
| `slice-closed` | the slice's last task passes `verify --commit`, or `ktb plan --close` closes it | `verify --commit`, `plan --close` | that commit, or the tree |
| `task-stopped` | `verify` stops a task of the intent (status `stopped`) | `verify` | the tree |

`verify --commit` compares HEAD with the commit it is about to make: its trailers, and the files as the index holds them, so it reads citations from what it commits, not from uncommitted edits. A merge commit that `verify` makes writes no moves; the next `sync` catches its events. If the commit fails, the moves `verify` wrote for it are removed.

`sync` compares the commit it last moved intents for with HEAD, so it catches commits ktb didn't make, such as a hand commit or a teammate's. Its first run only marks HEAD. It writes the moves and leaves them in the tree, for you or for the next task commit of that intent to commit.

`verify --commit` and `sync` see a dependency finish only through commits: a commit that carries it, or citations that build it. A dependency you move to a `done` status with `--state` fires `deps-done` on the spot, in that command.

Not events: a PR opened, a review approved, a merge, a deploy, a live check, or an answered question. ktb sees none of them: it never opens PRs or reads GitHub, and questions don't link to intents. Move an intent for those with `--state` (below).

## Moves

A status lists the events that move an intent out of it, and where to:

```toml
[[status]]
name = "in-progress"
active = true
on = { built = "review", task-stopped = "blocked" }
```

- **Edge-triggered.** A move fires when a ktb command sees the event happen while the intent is in that status. A condition that was already true when the intent entered the status moves nothing. So if you move an intent back after its checks were cited, it stays where you put it.
- **One step per event.** The new status's own moves wait for a later event, so moves never chain. When several events fire at once, the first one listed in the status's own `on` wins.
- **The mark.** Each move restates the intent as `--state` does: the body is kept and its `Status:` lines are set. It adds the tag `moved-by-ktb` and a last body line such as `Moved: in-progress -> review on built (abc1234)`, naming in parentheses the commit, slice or record that the entry's `commit` gives (below), when there is one. A citation of the old id still counts for the moved intent.
- **A person wins.** `--state` drops the mark and the `Moved:` line. A hand change after an event stays.
- **The slice follows.** A move or a `--state` restatement gives the intent a new id. A slice planned for it follows to that id: `plan` and `verify` carry it over when they move the intent or next read the slice, and their replies say so in `slice_intent` (`from`, `to`). The slice's later commits name the new id in `Ktesio-Intent:`, `verify` asks for tests that cite the new id and still takes a test that cites an older id of the same text, and `status` resumes the slice. An intent rewritten with another body is not followed. Records written earlier keep the old id in their links, since records are never edited.
- **Rules.** An event must be one of the seven. A move must lead to another defined status. A move can't lead from a `done` status to one that isn't: only a person moves finished work back. The moves can't form a cycle. A table that breaks a rule is refused, naming the status.

## How moves are written

- **One writer at a time.** Every command that writes moves takes an operating-system lock on `.ktesio/cache/moves.lock`. It waits up to 30 s for another writer; if the wait runs out, the command fails and names the pid of the `ktb` still writing. The system lets go of the lock when that `ktb` exits, even when it crashes or is killed, so there is never a lock to remove by hand, and the file itself stays. Don't remove `moves.lock` or `vet.lock`, even when an older `ktb` tells you to: after an upgrade, restart your hosts so `ktb mcp` runs the same version as the CLI. Holding the lock, it reads the records again and drops a move whose intent record is no longer live, or no longer in the status the move leaves.
- **The sync mark.** `.ktesio/cache/moved` holds the full id of the HEAD that `sync` last moved for, then one line per move it wrote that is not committed yet. A listed move you discarded uncommitted is written again by the next `sync`, for the same event and commit, while its intent is live in the status it leaves. A line whose first id is `-` is a move this `ktb` could not write, as a [newer `ktb` wrote the intent](@/docs/records.md#records-a-newer-ktb-wrote): `sync` names it each time until a `ktb` that reads all of it writes the move, or the intent leaves that status. `.ktesio/cache/` is ignored by git, so `git clean -x` removes the mark, and the next `sync` is a first run: it only marks HEAD. The mark is saved through a temp file and a rename, so a full disk or a read-only file leaves the old mark whole. When it cannot be saved, the moves still stand, the reply's `warning` names the file and the error, and the next `sync` reads the same commits again; the re-check under the lock keeps an intent from moving twice. That `sync` lists the moves it finds uncommitted for those commits, so one you discard later is still written again. A mark, or a `.ktesio` or `.ktesio/cache` folder, that is a symlink is not followed: it reads as no mark, and the save fails with a `warning`.
- **A partial clone.** Moves are worked out from every file of a commit. A clone made with `--filter=blob:none` fetches the ones it lacks; when it can't (offline), `verify --commit` makes the commit without those moves and says so in `flags`, with the `slice-closed` move it held back because the status lists another event first, and `sync` says so in `warning`. The next `sync` that reaches the remote makes them, if an earlier one set the mark.
- **Uncommitted records.** `sync` reads an intent whose record is not in HEAD as it is (edited, or restated and not committed) against the record of its chain that HEAD holds. With the same status there, it is evaluated from where that record entered the status. With another status, or none committed, it entered after HEAD, and the window moves nothing.
- **Records added in the window.** An intent whose record a commit in the window added entered its status at that commit, so only later events move it. `sync` reads the facts at such commits for at most 8 commits per run; an intent that entered at any other commit sees no event in that run.
- **A broken table.** A `ktesio.toml` that can't be read or breaks a rule is an error for `sync`, `verify --commit` and `record --state`, and a warning in `plan`'s reply. It is never read as the built-in four without moves.
- **The `Moved:` line.** Only the last non-blank body line of a record tagged `moved-by-ktb` is read as ktb's `Moved:` line and left out when bodies are compared. A `Moved:` line anywhere else, or in a record a person wrote, is the record's own text.
- **Two clones.** Move ids are random, so two clones that each run `sync` after one pull can each move the same intent. After a merge both records are live: the next move picks the newer, and both count as active until a person supersedes one. `check` doesn't flag it yet.

## Built work is never rebuilt

An intent is built when every `acN` check is cited and every intent it depends on is finished. With no checks, it is built when a commit carries its `Ktesio-Intent:` trailer or, for a goal, when all its parts are finished. This rule is computed from the code and git, as it always was, and it wins over the tag:

- `next` never offers a built intent, whatever its status says.
- A built intent unblocks its dependents.
- A goal run passes over it.

Reporting still follows the tag. The Statuses table shows a built intent in the status it carries, and counts it in that status's `built`. In a repo with `[[status]]`, `check` warns (`status-behind`) about a built intent that sits in a status with no flags, so the tag doesn't lag behind the code for long.

## Changing a status

A person, a CI step or a tracker such as Fibery moves an intent by restating it:

```sh
ktb record intent --supersedes int-… --state review
```

- `--state` takes a defined name or alias, and refuses any other word with the list.
- `--supersedes` takes any id in the intent's restate chain and restates the live intent, so a caller that kept an old id still lands on the right record. The reply's `resolved_from` names the id it was given. An intent that a decision superseded (dropped) is refused, and so is a chain that forks (an intent split into parts): the message names the parts, and you restate the one you mean.
- It reads the chain and writes the new record holding the move lock (`.ktesio/cache/moves.lock`, above), so a move written at the same time is either seen and followed or waited for: the intent never gets two live successors. If another writer holds the lock for more than 30 s, the command fails and writes nothing.
- The command commits nothing: the caller commits `.ktesio/`.
- When the new status finishes the last dependency of an intent whose status moves on `deps-done`, the reply's `deps_moved` lists that move.

[Change an intent's state](@/docs/status.md#change-an-intent-s-state) says what the restated record keeps.

## Renaming old tags

Defining `[[status]]` doesn't rewrite any record. Tags written before, such as `status-open`, stay as they are and are undefined until you map them. Map them right after you define the table: until then an old `status-on-hold` reads as no status, so held work could be offered for building. That is why `next` asks for the mapping first. `ktb` rewrites old tags only through one command:

```sh
ktb record intent --map-status                           # dry run: what is undefined
ktb record intent --map-status open=ready-for-dev on-hold=backlog          # dry run
ktb record intent --map-status open=ready-for-dev on-hold=backlog --write  # restate
```

- Without `--write`, nothing is written. The reply's `map` lists each `OLD=NEW` pair with the `count` of intents it would restate and the first 20 of them, and `unmapped` lists the undefined words that no pair maps, with their counts.
- An undefined word that is an alias of a defined status is mapped to it on its own (`"by": "alias"`).
- An intent that carries a defined status besides an undefined word keeps its status: it is listed under `both` (the first 20; `both_count` counts them) and not restated. Settle it with `--state`, which drops the old word.
- `NEW` must be a defined name or alias. `OLD` may be any word, so a renamed status can be mapped too.
- With `--write`, each listed intent is restated to its new status. `written` counts them, and `restated` gives the old and new ids of the first 20. Nothing else is written. Commit `.ktesio/` afterwards. If a write fails part way, the error says how many were restated, and a new dry run shows what is left.
- An agent runs `--write` only after the person says yes to the dry run.

## Statuses on import

A first BMAD import can write this table from BMAD's story statuses, and later imports match their words against it. Words that match no status are listed, not guessed. `ktb import --no-statuses` keeps the built-in four, and a ktb older than the one that wrote the table refuses the repo. See [Statuses](@/docs/migrate.md#statuses).

## What shows the statuses

In a repo with `[[status]]`:

- `ktb status --json` has `statuses`: `list` gives each status with its fields, its flags, its `on` moves, `count` (active intents with that tag) and `built` (how many of those are built). `undefined` lists the undefined words on intents that have no defined status, with their counts; `both` counts intents with a defined status and an undefined word beside it; `untagged` counts intents with no status tag. `ktb status --left` gives each intent its `status` and, when a move put it there, `moved`: `from`, `event` and `commit`.
- `ktb digest` shows a Statuses table (Status, Intents, Built, Moved in) and a Moves table of the status changes committed since the digest start: Intent, From -> To, Event, Commit, and By (`ktb` or `person`). Moved in counts both ktb's moves and a person's changes into that status since the start. Event is `--state` for a person's change. The Moves table shows at most 10 rows.
- The replies of `plan`, `verify` and `sync` list the moves they wrote in `moved`; `record --state` lists them in `deps_moved`. Each entry has `from_id` (the record moved), `id` (the record written), `from`, `to`, `event`, `commit` and `path` (the file written). `commit` is the short HEAD `sync` read up to, the slice for `plan`, or the `--state` record's id for `record --state`. It is absent when not known yet: for `verify`, whose commit is being made, and for a stopped task.
- `ktb check` warns with `status-undefined` for each undefined word, and with `status-behind` for a built intent in a status with no flags.

Without `[[status]]`, none of these show, and `check` gives no status findings.

## Versions

`ktesio.toml` refuses unknown tables, so a `ktb` older than the one that added statuses refuses a file with `[[status]]`: every command exits 3 and names it. When `.ktesio/installed` names a newer `ktb`, the error adds that this `ktb` may be older and the cure (`ktb update`, then restart the session); releases before that print the bare `unknown field` error. That includes the MCP server, which runs the `ktb` installed on the machine, not the one the repo pins. Before you add statuses:

- Pin the version in the repo (for example, with mise) so every clone runs one that reads them.
- Update the global install too, since that is the `ktb` your agent's MCP server starts.

`ktb init` never writes `[[status]]`, so a repo without statuses stays readable by older versions.

## Worked example: heronis.run

heronis.run tracks seven steps. Its `ktesio.toml`:

```toml
[[status]]
name = "backlog"
description = "Written, not ready to build"
[[status]]
name = "ready-for-dev"
label = "Ready for Dev"
description = "Specced and approved; can be built next"
on = { planned = "in-progress", committed = "in-progress" }
[[status]]
name = "in-progress"
label = "In Progress"
description = "Being built"
active = true
on = { built = "review" }
[[status]]
name = "review"
description = "PR open, waiting for review or a GO"
next = false                        # moved to merged by a CI step on merge
[[status]]
name = "merged"
description = "Merged; production deploy or apply GO not run yet"
done = true
[[status]]
name = "deployed"
description = "Deploy/apply GO ran; live check not recorded yet"
done = true
[[status]]
name = "done"
description = "Verified live: post-deploy check passed, apply record written"
done = true
```

- `next` resumes an intent in In Progress first, then starts the first Ready for Dev or Backlog intent in build order.
- An intent in Review is never offered: it waits on a person or CI.
- Merged, Deployed and Done all count as finished, so a story's dependents may start once it merges.
- ktb moves a story Ready for Dev -> In Progress when `plan` opens its slice or a commit carries it, and In Progress -> Review when it is built, in the task commit that built it.
- Merge, deploy and the live check move a story with `--state` from heronis' CI or by hand. Backlog -> Ready for Dev stays a person's approval.
- Its older records carry `status-open`, `status-on-hold` and so on. A dry run of `--map-status` lists them, and `--write` after the owner's yes maps them.
