---
title: "Work as a team"
description: "What a team commits, how to review records, and how to keep every clone on the same config, the same ktb and the same next step."
weight: 46
extra:
  group: "guides"
---

Ktesio Build has no server and no accounts. A team shares it through git: the records, the config and the skills are files in the repo. This page is for a team that adopts it. It says what to commit, how to review it, and what stays on each machine.

## What is committed and what is not

| Path | In git | Holds |
| --- | --- | --- |
| `ktesio.toml` | yes | the config, one file for every engineer and host |
| `.ktesio/intents/`, `decisions/`, `contracts/`, `assumptions/`, `questions/`, `lessons/`, `controls/` | yes | the records, one Markdown file each |
| `.ktesio/installed` | yes | which `ktb` wrote the skills and agents |
| `.ktesio/learned/` | yes, once you share routing | routing outcomes, one file per checkout |
| `.agents/skills/`, `.claude/skills/`, `.claude/agents/`, `.github/agents/`, `.zcode/agents/` | yes | the skills and tier agents |
| `.mcp.json`, `.codex/config.toml`, `.agents/mcp.json` | yes | MCP settings for Claude Code, Codex and compatible hosts |
| `.opencode/` (`opencode.json` or `opencode.jsonc`, `agents/`) | yes | OpenCode's MCP entry and tier agents |
| `.cursor/`, `.agent/rules/`, `.windsurf/rules/`, `.clinerules/`, `.roo/mcp.json` | review the files `init` writes | editor rules and repo MCP settings |
| `GEMINI.md`, `.gemini/settings.json`, `.aider.conf.yml` | review the files `init` writes | Gemini CLI and Aider setup |
| `~/.gemini/antigravity/mcp_config.json`, `~/.codeium/windsurf/mcp_config.json` | no, user-level | Antigravity and Windsurf MCP settings |
| `AGENTS.md`, `CLAUDE.md` | yes | the managed rules block and its import |
| `.ktesio/cache/` | no, git-ignored | the index and the run state: slices, tasks, attempts, outcomes, logs |
| `~/.codex/ktb-*.config.toml` | no, user-level | the Codex tier profiles |

`ktb init` writes `.ktesio/.gitignore` with `cache/` in it, so nothing needs adding to your own `.gitignore`. [Hosts](@/docs/hosts.md#what-init-writes) lists the files for each host.

Two things follow from the split:

- **A clone includes the shared setup.** Only user-level files need setup on each machine when the host is already configured.
- **Run state stays local.** A slice planned in one clone can't be resumed in another. What travels is what was committed: the code, the records and the commit trailers. From those, `ktb status` names a branch's slice and its review lenses in any clone or worktree (see [Review lenses](@/docs/verification.md#the-slice-s-lenses-from-any-checkout)).

## Add an engineer

1. Install `ktb`. If the repo pins a version, `mise install` does it.
2. Clone the repo and run `ktb doctor` in it. Exit 0 means `ktb` is on PATH, the config parses, git can read the checkout, this `ktb` can use the index and the MCP server answers.
3. Restart the host session. Claude Code asks once to approve the `ktesio` server. Codex loads `.codex/config.toml` only in a project you trust.

For Codex, Antigravity or Windsurf, preview user-level changes with `ktb init --dry-run`. Run `ktb init --yes` once per machine to apply them.

An engineer on a host the repo doesn't have yet runs `ktb init --host copilot` (substitute the [host key](@/docs/hosts.md)) and commits the result: a `[tiers.copilot]` table appended to `ktesio.toml`, and that host's agent files and MCP entry.

## Review records in pull requests

A record is a Markdown file with TOML front matter, so a pull request shows every decision the change rests on, next to the code. [Records](@/docs/records.md) has the format. When you review:

- **Read the new decisions.** Each one is a new file under `.ktesio/decisions/`. The title states the choice. The body says why, and what would make you revisit it.
- **Check `paths`.** They decide which context packs include the record, and when `ktb check` flags it as stale.
- **Expect new files, not edits.** A record is never edited once something depends on it. A change of mind is a new record that `supersedes` the old one. Push back on a diff that rewrites an existing record.
- **Look at the assumptions.** A file under `.ktesio/assumptions/` is a call the agent made without asking. `ktb accept` or `ktb reject` turns it into a decision.
- **Look for the `unattended` tag.** A goal run takes the recommended answer to each question and records it as a decision tagged `unattended`. Nobody chose those.
- **Treat status tags as claims.** An intent tagged `status-done` counts as done in every clone that pulls it, and a goal run passes over it without building it.

Each planned task's commit carries trailers that name its task, slice, intent and assumptions. See [Commit trailers](@/docs/verification.md#commit-trailers).

Run `ktb check` before you merge. It exits 1 on an invalid record file, a link to a record that doesn't exist, or a contradiction.

## Why record ids don't collide

A record id is its kind's prefix and six random characters, such as `dec-azbncm`, and each record is its own file. Two branches that both record decisions add two different files. Git merges them without a conflict, and no counter has to be kept in step.

What can still clash is the meaning. If two branches each record a decision with the same `subject`, both files merge cleanly, and `ktb check` then reports a `contradiction` until one supersedes the other or `depends_on` it.

## One config for every engineer and host

`ktesio.toml` is committed, so every clone plans, packs and verifies by the same rules. [Configuration](@/docs/configuration.md) lists every key. The tables that matter most to a team:

| Table | What the team shares |
| --- | --- |
| `[tiers.<host>]` | one table per host, so engineers on Claude Code and on Codex work in one repo. Each maps fast, balanced and deep to that host's model and effort |
| `[budgets]` | the size of a context pack per tier and the cap on a `recall` reply |
| `[verify]` | what "done" runs: the same commands and rules for every task, whoever's agent ran it |
| `[guard]` | which tags always ask a person, and how far an assumption may run |
| `[run]` | the spend cap of a goal run |

The default tiers for hosts other than Claude Code use `model = "default"`, the host's own model, so no machine-specific model name is committed. Pin a model per tier when the team wants the same one everywhere.

An unknown key in `ktesio.toml` is an error. A key that a newer `ktb` understands stops an older one, which is one more reason to pin the version. Records are read more loosely: once `.ktesio/installed` names the newer `ktb`, an older one reads its records without the parts it does not know, and does not restate them (see [Records a newer ktb wrote](@/docs/records.md#records-a-newer-ktb-wrote)).

## Keep everyone on the same ktb

`ktb` has no version setting of its own. Pin it with a tool manager, so every machine and CI job runs the same binary. See [Pinning a version for a repo](@/docs/getting-started.md#pinning-a-version-for-a-repo).

The skills and agents are files in the repo, so they have a version too. `ktb init` records it in `.ktesio/installed`: the `ktb` version and a hash of the packaged skills, agents and rules. Commit that file with them. It is how a clone knows whether the files match its `ktb`:

| Situation | What you see | What to run |
| --- | --- | --- |
| your `ktb` is newer than the files | a `skills` line in `status`, an `installed files` row in `ktb doctor`, one line on stderr on a terminal | `ktb init`, then commit |
| a teammate's newer `ktb` wrote the files | the same places say the files are from a newer `ktb` | `ktb update`, or `mise install` when the repo pins |
| a newer `ktb` on this machine made the index | `sync`, `pack` and the other commands that need the index exit 3 and name both versions | the same, or `ktb sync --full` to stay on the older one |

`ktb init` from the older `ktb` stops before it writes older files over newer ones, so two engineers on different versions don't rewrite each other's skills.

After an update, restart your agent sessions. A session keeps the `ktb mcp` server it started until it ends; its replies say so once a newer `ktb` is installed or wrote the repo's index, and it stops writing then.

## After a pull

Run `ktb sync`, or the `ktb-sync` skill. `pack`, `plan` and `check` sync before they answer anyway. What `ktb sync` adds is its reply: `affected` lists the records whose `paths` cover code the pull changed. Read those again with `ktb recall <ids> --full`. If one no longer matches the code, supersede it.

Records your teammates merged need nothing more. The next pack includes the ones that apply, and `plan` counts a call as settled when a pulled decision has its `subject`.

## The same next step in every clone

Clean clones at the same commit share acceptance checks, test citations, commit trailers and status tags. Local edits and unfinished plans can change the answer. An uncommitted citation on an open or stopped plan cannot finish a goal. A running verification, a stopped slice or a cap question belongs to this checkout. See [What's left and what's next](@/docs/status.md#what-s-left-and-what-s-next).

A record has no owner. `next` can name the same intent for two engineers, so agree who builds what in your tracker. An intent's `ref` holds the tracker reference.

For GitHub Issues, link an intent with a `ref` such as `#42`. Check the repository first. The [tracker command](@/docs/cli.md#tracker) uses the issue number in the selected repo. With an authenticated GitHub CLI, preview the direction you need and review the changes before removing `--dry-run`.

```sh
ktb tracker pull --repo owner/repo --dry-run  # issue status to local intents
ktb tracker push --repo owner/repo --dry-run  # local status to GitHub
```

## Share what routing learned

Routing learns from outcomes, and outcomes live in each clone's run state. To pool them:

```sh
ktb share      # writes .ktesio/learned/<member>.toml; commit it
```

With `[team] share = true` in `ktesio.toml`, every task commit refreshes the file as well. With `[team] auto_share = true`, verify automatically refreshes this clone's file (recording each task's language alongside its kind and tier) and `plan` applies cross-language/tier team priors to cold-start task kinds so fresh clones avoid unnecessary retries. Either way, commit the file like code: that is what shares it.

To share organizational decisions, contracts and lessons across multiple repositories without copying files, list read-only local paths under `[memory] shared = ["../org-standards"]` in `ktesio.toml`: `recall`, `pack`, `check` and `ui` read them with explicit `shared:<label>` provenance and never write into shared paths.

The file holds counts and nothing else. An example:

```toml
# Ktesio Build routing outcomes from one clone: counts per task kind and tier.
# Written by `ktb share`; merge like code.
member = "mbr-4k2m9p"

[[row]]
kind = "feature"
tier = "balanced"
n = 12
first = 10
tokens = 418000
usd = 3.1
```

- **One row per task kind and tier:** the number of outcomes, the first-try passes, the tokens and the USD.
- **No task text and no names.** The member id is random. It is made once per checkout and kept in the run state and in the git dir (`ktesio-member`).
- **One file per checkout,** so two engineers never edit the same file, and neither do two branches: a linked worktree has its own run state, id and file.
- **It outlives the cache.** After `git clean -fdx` or a deleted `.ktesio/cache`, the next `share` takes the id from the git dir and adds to the counts in that file. When the run state and the git dir disagree, the run state wins.

`ktb plan` reads every other member's file, so a teammate's runs teach your router. It skips a file that is a link, a FIFO or not a regular file, is over 256 KiB, doesn't parse, or has a row counting more than 1,000,000 outcomes. Each skipped file is named in the plan's `warn` list, and the plan goes on without it: fix or delete the file. A `.ktesio/learned` folder that is a link is not followed; plan names it and reads no file in it. [Routing and learning](@/docs/routing.md#teams) says how the counts are used.

## Two sessions in one checkout

`ktb verify --commit` commits a planned task's own changes and nothing else: the paths under the task's `files`, the paths you staged before it ran, and the records its slice wrote. Every other change in the tree stays out and is listed in `left_out`. Two sessions in one working tree, or two tasks running side by side, don't commit each other's work. See [Verification and review](@/docs/verification.md).

> [!NOTE]
> The checks still run on the whole tree. Another session's half-finished edit can fail your task's tests. Give each session its own git worktree when that matters: a worktree has its own `.ktesio/cache/`, so its own index and run state.

To bring a branch in, run `git merge --no-commit BRANCH`, resolve the conflicts, then `ktb verify merge --commit`. See [Merges](@/docs/verification.md#merges).

## Track cost

`ktb report` prints the cost per merged change, release over release. Two things to know before a team reads it:

- **It reads this clone's run state.** It counts the tasks that ran in this clone, not the team's total.
- **A change counts once its commit is on `HEAD`.** A squash or rebase merge gives the work a new commit id, so those tasks are listed as unmerged.

To give every engineer's goal runs the same cap, set `max_usd` or `max_tokens` under `[run]`. [Budgets and cost](@/docs/budgets.md#cost-per-merged-change) covers the report, and [Spend caps](@/docs/budgets.md#spend-caps) covers the caps.
