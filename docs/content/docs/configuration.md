---
title: "Configuration"
description: "Every ktesio.toml table and key with its default, and the environment variables ktb reads."
weight: 62
extra:
  group: "reference"
---

`ktesio.toml` sits in the repo root and holds every setting. `ktb init` writes it with `[budgets]` and one `[tiers.<host>]` table per host. Edit it freely: a rerun of `init` adds the table of a new host and keeps your edits. A running `ktb mcp` server reads the file again on its next tool call. Read this page when you want to change a default.

Every table is optional. So is every key, with two exceptions: a `[tiers.<host>]` table needs all three tiers, each with a `model` and an `effort`, and a rule needs its `path`. An unknown table or key is an error: `ktb` exits 3 and names it.

An example with the settings teams change most:

```toml
[budgets]
fast = 4000
balanced = 12000
deep = 30000
reply = 2000

[tiers.claude]
fast = { model = "haiku", effort = "low" }
balanced = { model = "sonnet", effort = "medium" }
deep = { model = "opus", effort = "high" }

[tiers.codex]
fast = { model = "default", effort = "low" }
balanced = { model = "default", effort = "medium" }
deep = { model = "default", effort = "high" }

[verify]
commands = ["cargo fmt --all --check", "cargo clippy --all-targets -- -D warnings", "cargo test"]

[[verify.rules]]
path = "src/pay/**"
require = ["integration"]
levels = { integration = "cargo test --test it" }
coverage = 80.0
coverage_cmd = "scripts/coverage.sh"

[guard]
always_ask = ["public-api"]
risk = { money = ["src/pay/**"], auth = ["src/auth/**"] }

[run]
max_usd = 20.0

[team]
share = true
```

## `[budgets]`

Token budgets. [Budgets and cost](@/docs/budgets.md#token-budgets) explains how they are used.

| Key | Default | What it does |
| --- | --- | --- |
| `fast` | `4000` | tokens in a context pack for the fast tier |
| `balanced` | `12000` | tokens in a context pack for the balanced tier. `ktb pack` uses this tier when you name none |
| `deep` | `30000` | tokens in a context pack for the deep tier |
| `reply` | `2000` | the most tokens in one `recall` reply. `more` in the reply counts the records left out |

## `[tiers.<host>]`

Use one table per [host key](@/docs/hosts.md), such as `[tiers.claude]` or `[tiers.gemini]`. The tables present are the hosts the repo is set up for. Each maps Ktesio Build's three tiers to that host's model and effort.

| Key | What it does |
| --- | --- |
| `fast` | `{ model = "...", effort = "..." }` for small, clear tasks |
| `balanced` | the same, for most features and fixes |
| `deep` | the same, for new architecture and hard debugging |

`model` is the host's name for a model. `default` means the host's own default model, so the tier differs by effort only. `ktb init` writes these defaults:

| Host | fast | balanced | deep |
| --- | --- | --- | --- |
| `claude` | `haiku`, `low` | `sonnet`, `medium` | `opus`, `high` |
| `codex` | `default`, `low` | `default`, `medium` | `default`, `high` |
| `copilot` | `default`, `low` | `default`, `medium` | `default`, `high` |
| `zcode` | `default`, `low` | `default`, `medium` | `default`, `high` |
| `opencode`, `cursor`, `gemini`, `antigravity`, `windsurf`, `cline`, `aider` | `default`, `low` | `default`, `medium` | `default`, `high` |

Claude Code resolves `haiku`, `sonnet` and `opus` to the newest model of each family. The other hosts default to `default` so that no machine-specific model name is committed. Set a model per tier to pin one.

The tier agent files and the Codex profiles are written from these tables. After you edit a tier, run `ktb init` to rewrite them. [Hosts](@/docs/hosts.md#what-each-host-can-do) says where each host can apply a per-task model.

## `[index]`

What `ktb sync` reads and how it embeds. See [Context packs](@/docs/context.md).

| Key | Default | What it does |
| --- | --- | --- |
| `model` | `"minishlab/potion-base-8M"` | the embedding model: a hub name (`org/name`), a local folder, or `"off"` |
| `skip` | `[]` | extra paths or globs to skip, on top of `.gitignore` and the built-in skips. `status` does not count tree signals (markers, skipped tests, unchecked boxes) under these paths; the built-in skips do not apply there |
| `max_file_kb` | `1024` | files larger than this are skipped |

## `[verify]`

What `ktb verify` runs for every task. See [Verification and review](@/docs/verification.md).

| Key | Default | What it does |
| --- | --- | --- |
| `commands` | `[]` | commands replace the detected ones and run in order by default. Each must exit 0. An entry can also be `{ run = "npm test", paths = ["web"], graph = true }`, which runs only for a change under its paths (or transitively reaching them when `graph = true`): see [Commands with paths](#commands-with-paths) |
| `parallel` | `false` | run independent verification commands concurrently while preserving deterministic output order, check caching and signal/MCP cancellation |
| `graph` | `false` | expand path-scoped `[verify] commands` through the code index's transitive dependency graph (falling back to running all when the index is missing or stale) |
| `detect` | `true` | with no `commands`, run the test, type and lint commands detected from the repo. `false` runs none: only task checks, rules and controls |
| `env` | `{}` | variables set for every command verify runs, such as `{ CI = "1" }` |
| `detach` | `true` | run each command in its own process group with no stdin, so a timeout or Ctrl-C ends everything it started. `false` runs it as from your shell: in `ktb`'s process group, with the terminal as stdin when `ktb` has one. On Windows a timeout ends the command's whole process tree either way |
| `require_ac_tests` | `true` | each acceptance check of the intent must be cited by a test, as `int-xxxxxx#ac1`. A `docs` or `chore` task cites its checks in the commit |
| `full` | `false` | run all repository lanes for code changes without cached passes or Cargo package narrowing |
| `timeout_s` | `900` | seconds one command may run. `ktb verify --timeout` or `KTESIO_VERIFY_TIMEOUT_S` overrides it for one run |
| `commit_timeout_s` | `300` | seconds `git commit` may take, hooks and signing included, for a task's commit and a revert's. Past it git is stopped and verify errors with the index as it was. Raise it for a slow pre-commit hook |

### Commands with paths

```toml
[verify]
commands = [
  "cargo fmt --all --check",
  { run = "npm test --workspace web", paths = ["web", "packages/**"] },
]
```

By default a command with `paths` runs when a changed file is under one of them. Set `graph = true` to include dependent files as well. A command written as a string has no path filter. If every change is under `.ktesio/`, verification skips the repo commands. Each path is a file, a folder or a glob from the repo root. `*` stands for any part of one name and `**` for any number of folders, so `*.ts` covers only the top folder and `**/*.ts` every folder. `[` is an ordinary character, as in `app/[id]`. The list must name everything the command reads: a test that checks a runbook in `docs/` needs that file in its paths. [What a command's paths leave out](@/docs/verification.md#what-a-command-s-paths-leave-out) says when all commands run anyway.

`run` and `paths` are required. `graph` is optional. An unknown key, an empty list, or a path no file can match (a leading `/` or `./`, `..`, `//`, `!`, `?`, `{a,b}`, a backslash, `**` inside a name as in `web/**.js`, or `[jt]` next to a `*`) is an error with exit 3.

`ktb` 0.0.35 and older don't know this form. They refuse the whole file (`invalid type: map, expected a string`) with exit 3 in every command that reads it, so nothing is skipped in silence. Move everyone to a newer `ktb` before you use it.

## `[[verify.rules]]`

Per-path rules, one `[[verify.rules]]` table each. A rule applies to a task when one of its changed files, or one of the files it names, matches `path`.

| Key | Default | What it does |
| --- | --- | --- |
| `path` | required | the files the rule covers: a path, a folder or a glob |
| `require` | `[]` | names of the test levels that must run for these files |
| `levels` | `{}` | the command for each level name, such as `{ integration = "cargo test --test it" }`. A required level with no command fails verify |
| `coverage` | none | the minimum line coverage, in percent |
| `coverage_cmd` | `""` | the command that measures coverage. Set both `coverage` and `coverage_cmd` to enforce the floor. The command must exit with status 0. Verify reads the last whitespace-separated word ending in `%`. It must be a finite percentage from `0%` through `100%`, such as `82.5%` |

## `[guard]`

How `ktb plan` decides to ask, probe or assume. See [Planning and the guard](@/docs/planning.md).

| Key | Default | What it does |
| --- | --- | --- |
| `leash` | `2` | how many tasks may build on a costly assumption before its branch pauses |
| `always_ask` | `[]` | tags that always ask, whatever the confidence |
| `risk` | `{}` | tag to paths: code under these paths carries the tag. `{ money = ["src/pay/**"] }` tags every task that touches `src/pay/` as `money` |

## `[run]`

How `ktb run` drives tasks and goals headless. See [Headless and goal runs](@/docs/run.md).

| Key | Default | What it does |
| --- | --- | --- |
| `host` | `""` | the host to run on: a `[tiers]` key. Empty means the host `ktb` runs inside, else the first one in `ktesio.toml` |
| `cmd` | `""` | a custom runner, in place of a host CLI (see below) |
| `parallel` | `false` | run independent tasks in the same dependency group concurrently in ephemeral isolated git worktrees and merge passing commits in deterministic order. [Focused runs](@/docs/run.md#run-a-slice) stay sequential |
| `timeout_s` | `1800` | seconds one attempt may take |
| `stall_s` | `600` | stop an attempt that changes no file for this many seconds. `0` turns it off. The check is a read-only `git status` that takes no lock, every 10 s (or every `stall_s`, if that is shorter). One that takes longer than that is stopped and settles nothing, so a hook that hangs leaves the attempt to `timeout_s`, which the checks' own time counts toward |
| `max_usd` | `0.0` | goal runs: the spend cap in USD. `0` means none |
| `max_tokens` | `0` | goal runs: the spend cap in tokens. `0` means none. A goal run needs one cap, here or as a flag |
| `goal_tier` | `"balanced"` | the tier of the session that plans and drives each intent of a goal: `fast`, `balanced` or `deep` |
| `session_s` | `7200` | seconds one intent's session may take, its nested runs included |
| `cap_wait_s` | `1800` | seconds to wait for an answer when a session reaches the cap. With no answer the session is paused |

### A custom runner

`cmd` runs any CLI in place of a host's. `ktb run` starts it with `sh -c`, once per attempt:

- The prompt arrives on stdin.
- `KTESIO_TIER`, `KTESIO_MODEL`, `KTESIO_EFFORT` and `KTESIO_TASK` are set in its environment.
- It reports usage with a stdout line `ktesio-usage: TOKENS [USD]`, where `TOKENS` is the call's total. The last such line wins. While the call runs, a line counts toward a goal's cap once its newline is printed.

A goal run stops after a call that reports no usage, because the cap can't be enforced after that.

## `[trackers]`

Configure commit trailers and [GitHub Issues sync](@/docs/cli.md#tracker). Only `ktb tracker` syncs issues.

| Key | Default | What it does |
| --- | --- | --- |
| `trailers` | `false` | add the intent's `ref` to each task commit as a trailer |
| `trailer` | `""` | the trailer's format, with `{ref}` for the reference. Empty means `Refs {ref}` |
| `pr` | `false` | parsed, and nothing reads it yet. Setting it changes nothing |
| `github` | `""` | GitHub repository (`owner/repo`) for `ktb tracker pull|push` (defaults to `origin` remote when unset) |
| `label_prefix` | `""` | prefix for managed GitHub status labels (`status:` when empty) |
| `status_labels` | `{}` | optional map from `[[status]]` name to exact GitHub label name |

## `[team]`

| Key | Default | What it does |
| --- | --- | --- |
| `share` | `false` | refresh `.ktesio/learned/<member>.toml` on each task commit. See [Work as a team](@/docs/teams.md#share-what-routing-learned) |
| `auto_share` | `false` | automatically export sanitized per-member routing outcomes (with language) on verify and apply cross-language/tier team priors to cold-start tasks |

## `[memory]`

| Key | Default | What it does |
| --- | --- | --- |
| `shared` | `[]` | read-only local directories supplying shared org decisions, contracts and lessons with explicit `shared:<label>` provenance across `recall`, `pack` and `check` |

## `[check]`

| Key | Default | What it does |
| --- | --- | --- |
| `keep_citations` | `[]` | paths or globs whose citations of superseded record ids stay as written: `ktb check` gives them no `stale-citation`. See [Drift](@/docs/records.md#drift) |
| `shared` | `[]` | paths or globs of shared files that every slice appends to, such as a deferred-work ledger. An assumption that `plan` writes leaves them out of its `paths`, so a new entry there doesn't make it `stale`. Changelogs, release notes and `.ktesio/` are always left out. See [The leash](@/docs/planning.md#the-leash) |

A `ktb` older than a key here refuses the whole `ktesio.toml`, so add `[check]` keys once everyone on the repo runs a version that knows them. `shared` is new in 0.0.27.

## `[[status]]`

One table per intent status, in column order. With none, the built-in `open`, `in-progress`, `on-hold` and `done` apply. `ktb init` never writes it, and a `ktb` older than this feature refuses a file that has it. See [Status rules](@/docs/statuses.md).

| Key | Default | What it does |
| --- | --- | --- |
| `name` | required | `a-z`, `0-9` and inner dashes: the tag `status-<name>`, the word `--state` takes |
| `label` | the name | the name people see |
| `description` | `""` | what the status means |
| `aliases` | `[]` | other words `--state` and `--map-status` accept for it |
| `done` | `false` | finished: never next, unblocks dependents, counts in `done` |
| `active` | `false` | being worked on: `next` resumes it first |
| `next` | `true` | `false`: never next, and a goal run stops at it |
| `on` | `{}` | moves out of it, `event = "status"`: `planned`, `committed`, `checks-cited`, `built`, `deps-done`, `slice-closed`, `task-stopped`. See [Moves](@/docs/statuses.md#moves) |

## Environment variables

Variables `ktb` reads:

| Variable | Effect |
| --- | --- |
| `KTESIO_HOME` | the folder for the embedding model and the update check. The default is `ktesio` in the user cache folder: `$XDG_CACHE_HOME`, else `~/Library/Caches` on macOS and `~/.cache` elsewhere |
| `KTESIO_NO_PRICE_FETCH` | set it to `1` or any other value to disable public [API price lookups](@/docs/workflow.md#estimate-model-use-from-current-prices) for measured usage. Unset it to enable lookups again |
| `KTESIO_NO_UPDATE_CHECK` | `1` (any value but empty or `0`) turns off the daily check for a newer `ktb`. It is already off when `CI` is set or an agent runs `ktb` |
| `KTESIO_INDEX_ENDPOINT`, `KTESIO_RELEASES_ENDPOINT` | where `ktb update` reads the crates.io index and the release archives (default `https://index.crates.io` and the GitHub releases), for mirrors and tests. https or file only |
| `KTESIO_HF_ENDPOINT` | where the embedding model is fetched from (default `https://huggingface.co`) |
| `KTESIO_CLAUDE_BIN`, `KTESIO_CODEX_BIN`, `KTESIO_COPILOT_BIN`, `KTESIO_OPENCODE_BIN` | the host binary `ktb run` starts |
| `KTESIO_LINGER_S` | seconds a finished Claude run may stay open before it is ended (default 30) |
| `KTESIO_RECHECK_ALL` | `1` enables `[verify] full` for this process |
| `KTESIO_VERIFY_TIMEOUT_S` | seconds each verify check may run, over `[verify] timeout_s`; `verify --timeout` wins over it |
| `KTESIO_GIT_TIMEOUT_S` | seconds one git read may take (default 45). Past it git and the hooks it runs are stopped, and the command exits 3. A value that is not seconds above 0 (`120s`) is not used, and that error names it. Raise it for a repo where `git status` is slower than that |
| `KTESIO_APPS_DIR` | where `ktb` looks for `ZCode.app` (default `/Applications` on macOS) |

Variables `ktb` sets for what it starts:

| Variable | Set for | Holds |
| --- | --- | --- |
| `KTESIO_TIER`, `KTESIO_MODEL`, `KTESIO_EFFORT`, `KTESIO_TASK` | each attempt `ktb run` starts | the task's tier, model, effort and id |
| `KTESIO_GOAL_RUN` | the sessions of a goal run | the run's name, so nested runs are metered against its cap |

The install script has its own variables. See [Install](@/docs/getting-started.md#install).
