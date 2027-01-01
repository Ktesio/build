---
title: "CLI"
description: "Every ktb command with its flags, the output mode and the exit codes."
weight: 60
extra:
  group: "reference"
---

`ktb` is one binary with twenty-one commands. This page lists each one with its flags. Read it when you script `ktb`, or when a skill names a command and you want to run it yourself.

Nine of the commands are also MCP tools with the same name: `status`, `recall`, `record`, `sync`, `pack`, `plan`, `verify`, `check` and `digest`. The command takes the same input and prints the same JSON as the tool. [For agents](@/docs/agents.md) describes the tools and their replies. The other commands exist only on the command line.

## How commands behave

- **Finding the repo.** A command walks up from the current folder to the nearest `ktesio.toml`, and never past the root of the enclosing git repo. A clone inside another Ktesio Build repo is its own repo.
- **Output.** On a terminal, a command prints one short screen. When piped, commands normally print JSON on one line. Explicit formats such as `--format markdown` and `ui --html` keep their format.
- **Help.** `ktb help` prints every command. `ktb <command> --help` (or `-h`) prints that command's lines. `ktb --version` (or `-V`) prints the version.
- **Options.** A valued option takes `--key value` or `--key=value`. An option marked "repeat" can be given several times. An unknown option is a usage error.
- **Input.** `record` reads the record body on stdin. `plan` reads its JSON on stdin, or from `--file`.

## Commands

| Command | Does | MCP tool |
| --- | --- | --- |
| [`init`](#init) | sets up the repo and installs skills for your hosts | no |
| [`doctor`](#doctor) | tests each host and Ktesio Build's own parts | no |
| [`status`](#status) | repo state and the one next step | yes |
| [`recall`](#recall) | reads records | yes |
| [`record`](#record) | writes a record | yes |
| [`sync`](#sync) | updates the index | yes |
| [`pack`](#pack) | builds the context for a task | yes |
| [`plan`](#plan) | plans a slice of tasks | yes |
| [`verify`](#verify) | checks a task and commits it | yes |
| [`run`](#run) | runs planned tasks, or a whole goal, headless | no |
| [`check`](#check) | finds drift between records and code | yes |
| [`digest`](#digest) | one screen of what was built since the last digest | yes |
| [`accept`, `reject`](#accept-and-reject) | settle an assumption | through `digest` |
| [`import`](#import) | imports BMAD or SpecKit documents | no |
| [`report`](#report) | cost per merged change | no |
| [`ui`](#ui) | interactive terminal or single-file HTML dashboard | no |
| [`share`](#share) | writes this clone's routing outcomes for teammates | no |
| [`tracker`](#tracker) | syncs intents with GitHub Issues | no |
| [`update`](#update) | installs the latest `ktb` | no |
| [`mcp`](#mcp) | serves the nine tools over stdio | no |

### init

```text
ktb init [--host auto|HOST[,HOST...]] [--yes] [--dry-run]
```

Sets up the repo: `ktesio.toml`, `.ktesio/`, the skills, host-specific rules, agents and MCP entries where supported, and the `AGENTS.md` block. [Hosts](@/docs/hosts.md#what-init-writes) lists the files.

- `--host` takes `auto` (the default) or a comma-separated list of [host keys](@/docs/hosts.md), for example `--host codex,cursor,gemini`. `auto` covers the hosts in `ktesio.toml` (its `[tiers.<host>]` tables); in a repo with none yet, it covers the ones detected. A host detected in a repo already set up is named in a `hint`, and in `not_added` with `--json`, but not added: list it with `--host`.
- `--yes` also writes user-level files, such as the Codex tier profiles, without asking.
- `--dry-run` lists what a run would change and writes nothing.

### doctor

```text
ktb doctor
```

Prints a `yes`, `partial` or `no` row for each part of Ktesio Build and each host capability, with the fallback in effect. It takes no flags. It exits 3 when `config`, `on PATH`, `mcp server`, `git` or `records in git` is `no`, or when `.ktesio/cache/index.db` is damaged or a newer `ktb` made it. [Hosts](@/docs/hosts.md#what-doctor-shows) explains every row.

### status

```text
ktb status [--left [--skip N]]
```

Shows the host, the tier models, the last sync, open assumptions and questions, findings, and `next`: one action, its command and why.

- `--left` also lists what's left: unfinished intents, the open slice and signals from the tree. It lists 20 intents at a time.
- `--skip` with `--left` starts the list after the first N intents, for the next page.

See [Status, digest and settling](@/docs/status.md#what-s-left-and-what-s-next).

### recall

```text
ktb recall [ID..] [--kind K] [--text Q] [--from ID [--edge REL] [--depth N]] [--full] [--limit N] [--skip N]
```

Reads records, one line each. With ids, it returns those records in any state. Without ids, it returns active records.

- `--kind` keeps one kind: `intent`, `decision`, `contract`, `assumption`, `question`, `lesson` or `control`.
- `--text` searches record titles and bodies, by full text and by embedding. It syncs the index first.
- `--from` walks the links from one record, in both directions, and returns what it reaches, nearest first.
- `--edge` follows only one relation on that walk: `implements`, `depends_on`, `touches`, `verified_by` or `supersedes`. A link to a superseded record leads to the live record that superseded it, and the record's `followed` names the old id.
- `--depth` sets the hops of the walk. The default is 2 and the most is 4.
- `--full` prints whole bodies, with links, supersedes and tags.
- `--limit` sets how many records come back. The default is 20, or 10 for a `--text` search.

- `--skip` starts after the first N matches, for the next page.

The reply is cut to `[budgets] reply` tokens. A reply that holds only part of what matched is a page: `total` counts every match, `more` counts what comes after the page, and `page` says which part this is, such as `1-20 of 45, next skip 20`.

### record

```text
ktb record KIND --title T [--link REL:ID].. [--supersedes ID].. [--fresh]
           [--path P].. [--tag T].. [--subject S] [--ref R] [--source S]
           [--confidence 0-1 --leash N] [--check CMD --severity error|warn]  < body
ktb record intent --supersedes ID --state S
ktb record intent --map-status [OLD=NEW ...] [--write]
```

Writes one record and prints its id and path. `KIND` is one of the seven kinds. The body is read from stdin. [Records](@/docs/records.md) defines every field.

- `--title` is required. One line of at most 120 bytes: a longer one is refused, and nothing is written.
- `--link` adds an edge as `REL:ID`, `REL` one of `implements`, `depends_on`, `touches`, `verified_by`. Repeat. Any other relation is refused with that list.
- `--supersedes` names a record this one replaces. Repeat. The new record takes `source`, `ref` and `paths` from the old ones unless you set them, and the reply's `inherited` lists what it took. `--ref ""` writes no `ref`.
- Superseding a decision also replies with `built_on`. `commits` lists commits that touch the decision's paths and cite it. `path_only` counts commits that touch those paths without citing it. A terminal prints one `Built on dec-…:` header per decision, then indented `sha12  subject` lines for the commits that cite it, `... and N more commits` when the list was cut, `N other commits touch its paths without citing it, newest:` with up to three of those, `tasks not done: tsk-…` for the unfinished tasks, and `note: …` when a list may be short. It is read-only and lists what the old decision shaped, within fixed bounds: see [Superseding](@/docs/records.md#superseding).
- `--fresh` writes only what you gave, taking nothing from the superseded records.
- `--path` names a file, folder or glob the record applies to. Repeat.
- `--tag` adds a tag. Repeat.
- `--subject` is the key for what a decision or contract settles.
- `--ref` is a tracker reference, such as `LIN-123`, or a repo file the record restates, such as `docs/prd.md@FR-56: Refunds`. `check` warns when that file changes.
- `--source` says where an imported record came from.
- `--confidence` (0 to 1) and `--leash` (a number of tasks) are required on an assumption.
- `--check` (a command) and `--severity` (`error` or `warn`) belong to a control.
- `--state` restates an intent with another status. It needs kind `intent` and exactly one `--supersedes`, and takes only `--title` besides: any other option is refused. The new record keeps everything else, and the body's own status lines (`Status: …`, `**Status:** …` or `**Status**: …` at a line's start, outside code fences) take the new state: the whole value after the label is replaced. It reads nothing from stdin: the reply says `"body": "kept"`, counts the `status_lines` it set, and its `hint` gives the command for another body: record the intent again with `--supersedes`, `--title`, its tags and the body on stdin. `S` is one of the repo's statuses, or an alias of one: `open`, `in-progress`, `on-hold` or `done` unless `[[status]]` defines others. An id that was restated already resolves to its live intent, and the reply's `resolved_from` names the id given. When the new status finishes the last dependency of an intent that moves on `deps-done`, the reply's `deps_moved` lists that move. See [Status rules](@/docs/statuses.md).
- `--map-status` restates every live intent whose `status-OLD` tag an `OLD=NEW` pair names, and maps a word that is an alias of a status on its own. Without `--write` it writes nothing: its reply's `map` and `unmapped` list what it would do. See [Renaming old tags](@/docs/statuses.md#renaming-old-tags).

### sync

```text
ktb sync [--full]
```

Updates the index from changed files and records. The reply counts what changed and lists `affected`: records whose `paths` cover code that changed.

- `--full` parses every file again. Use it only when the index looks wrong, or to stay on this `ktb` after a newer one made the index: without it, `sync` then exits 3 and names both versions. Run state is kept. See [Two versions on one cache](@/docs/search.md#two-versions-on-one-cache).

With `[[status]]` moves, `sync` first moves intents for the events in commits since its last move run (kept in `.ktesio/cache/moved`), including ones ktb didn't make, and lists them in `moved`. It leaves the new records in the tree. If git can't read those commits (offline in a partial clone) or the mark cannot be saved, the reply's `warning` says so, the index is still updated and the next `sync` reads them again. `warning` also names the moves not made because [a newer `ktb` wrote the intent](@/docs/records.md#records-a-newer-ktb-wrote). See [Status rules](@/docs/statuses.md#events).

See [Context packs](@/docs/context.md).

### pack

```text
ktb pack [TASK|ID] [--file F].. [--id ID].. [--tier fast|balanced|deep]
```

Prints the context a task needs, cut to the tier's token budget. The argument is free text, a record id (usually an intent) or a task id from `plan`.

- `--file` names a file, folder or glob the task touches. Repeat.
- `--id` names a record to include. Repeat.
- `--tier` picks the budget: `fast`, `balanced` (the default) or `deep`.

See [Context packs](@/docs/context.md#build-a-pack).

### plan

```text
ktb plan [--file F]  < plan.json
ktb plan --close SLICE [--revert SHA]...
```

Plans a slice from JSON: a tier and a run line for each task, parallel groups, and a policy for each call. The input shape is in [For agents](@/docs/agents.md#plan-input).

- `--file` reads the JSON from a file. Without it, `plan` reads stdin.
- `--close` takes a slice id, drops the slice's unfinished tasks, keeps the done ones and closes it. It reads no plan. The reply lists the slice's commits in `commits`; in a terminal, one per line, short sha first. Listing reverts nothing.
- `--revert` (with `--close`, repeatable) takes a commit of the slice, in full or a unique prefix, and reverts exactly the commits named, newest first, in one commit. It reads the branch's own commits, so list and revert before a squash merge. Run `ktb verify` or the repo's checks afterwards. Rewriting history after a revert (rebase, cherry-pick) loses the "already reverted" tracking, and hand-reverting a ktb revert commit leaves its originals hidden from the list. See [Planning and the guard](@/docs/planning.md#back-out-what-a-slice-committed).

See [Planning and the guard](@/docs/planning.md).

### verify

```text
ktb verify TASK [--commit [--tracked] [--message TEXT]] [--tokens N] [--timeout S]
```

Runs the task's check, the repo's tests, the per-path rules and the controls. `TASK` is a task id, free text, or `merge` while a merge is in progress. It exits 1 when a check fails.

- `--commit` commits the task on a pass, with the `Ktesio-*` trailers.
- `--tracked` is for free-text verify in a tree with untracked files: it commits tracked and staged changes and leaves other untracked files alone.
- `--message` (or `-m`) sets your own commit message. `--message -` reads it from stdin. It needs `--commit`.
- `--tokens` passes the tokens the host reported for the attempt, so the outcome isn't an estimate.
- `--timeout` gives each check S seconds in this verify, over `[verify] timeout_s`. It is never written to the repo, so `--commit` doesn't commit it. `KTESIO_VERIFY_TIMEOUT_S` does the same for every verify in its environment, such as the MCP server's.

See [Verification and review](@/docs/verification.md).

### run

```text
ktb run [SLICE|TASK] [--host H] [--parallel] [--dry-run]
ktb run --intent ID (--max-usd N | --max-tokens N) [--host H] [--dry-run] [--reset-spend]
ktb run --answer keep|pause|kill|continue|redo [RUN]
```

The first form runs planned tasks headless on their tiers: it verifies each one, retries, escalates, or stops that branch. With a slice id it runs the slice. With a task id it runs that task. With neither it runs the newest open slice. It exits 1 when a task didn't pass. A host failure (an outage or a spent quota) stops the run with no outcome recorded, the slice still open and `stopped` naming the error. So does an unfinished rebase, cherry-pick or merge in the checkout. SIGHUP leaves the slice open too; Ctrl-C and SIGTERM mark it stopped.

- `--host` picks the host CLI to start. Without it, `run` uses `[run] host`, then the host it runs inside, then the first host, alphabetically, among the tiers in `ktesio.toml` that can run headless. A `[run] cmd` in `ktesio.toml` replaces the host CLI.
- `--parallel` runs independent tasks in separate Git worktrees and applies passing commits in task order. A [focused outcome](@/docs/workflow.md#see-whether-the-outcome-advanced) keeps tasks sequential. See [Run](@/docs/run.md).
- `--dry-run` starts nothing. It lists each task with its tier and the command it would run.

The second form builds a goal: one headless session for each unfinished intent under it.

- `--intent` names the goal.
- `--max-usd` caps the spend in USD. Use it on a host that reports cost.
- `--max-tokens` caps the spend in tokens. A goal run needs one cap, from a flag or from `[run] max_usd` or `max_tokens`.
- `--reset-spend` stops counting the spend of earlier runs of the goal.
- `--dry-run` lists the unfinished intents in the order they would run.

The third form answers a goal run's question when a session reaches the cap.

- `--answer` takes `keep`, `pause`, `kill`, `continue` or `redo`, and optionally the run id. It takes no other option.

See [Headless and goal runs](@/docs/run.md).

### check

```text
ktb check [--all | --scope touched|all] [--format markdown]
ktb check --fix-citations [--all | --scope touched|all] [--dry-run]
ktb check --all --review
ktb check --confirm ID [--confirm ID ...] --expect DIGEST --note TEXT
ktb check --confirm ID [--note T]
```

Finds drift between records and code: invalid files, broken links, contradictions, dropped records, changed sources, missing paths, stale records, files citing superseded records and spent leashes. It exits 1 when a finding is an error.

- `--all` checks every record against git history. Without it, `check` looks at the records that cover changed files, plus the cheap whole-repo checks.
- `--scope` takes `touched` (the default) or `all`. `--scope all` is the same as `--all`, and it is the name the MCP `check` tool uses.
- `--format markdown` writes a concise GitHub-Flavored Markdown PR summary covering intents, AC status, drift findings and open assumptions, even when stdout is piped (used by `.github/actions/ktb-check/action.yml`).
- `--fix-citations` atomically updates stale superseded record IDs in eligible tracked files, respecting `[check] keep_citations`, dated documents/changelogs, imported source/ref documents and `.ktesio/`. Add `--dry-run` to preview without editing files.
- `--all --review` groups stale decisions by their full set of changed files. JSON puts those decisions in `groups` and keeps other findings in `findings`. See [Review shared changes](@/docs/records.md#review-shared-changes).
- Repeat `--confirm ID` to select decisions in one group. Include its `--expect` digest and a shared `--note`. The JSON reply lists the confirmations. Both review and confirmation are CLI commands.
- `--confirm ID` says a `stale` record still holds for the code as it is. It writes `.ktesio/confirmed/<ID>.toml` with each file under the record that `check` names (changed in the working tree, or committed after the record's `created` day) and its git blob id, and `check` leaves those files out until they change again. Records added after it are never listed: a new record is no change to a record over its folder. Commit the file. `--note` says why. The MCP tool does not take it. See [Drift](@/docs/records.md#drift).

### digest

```text
ktb digest [--since D] [--peek] [--format markdown]
```

Prints one screen: the commits built, the assumptions to settle, drift, open questions, tokens by tier, and suggested actions. It is Markdown with padded tables, the same text as the reply's `text` field. See [Digest](@/docs/status.md#digest).

- `--since` takes a date as `YYYY-MM-DD`, or unix seconds. The default is the last digest, or a week when there is none.
- `--peek` shows the digest without moving the "last digest" mark.
- `--format markdown` writes a concise GitHub-Flavored Markdown PR summary covering built commits, intents and ACs, unsettled assumptions, drift and cost by tier.

### accept and reject

```text
ktb accept ASM [--note T]
ktb reject ASM [--note T] [--revert]
```

Settle an assumption. `accept` turns it into a decision. `reject` writes a "Rejected:" decision and lists the commits built on the assumption.

- `--note` adds your reason to the decision.
- `--revert`, on `reject`, reverts the code of those commits in one commit and keeps every record.

Over MCP, the `digest` tool does both, with `accept` or `reject` and the assumption id.

### import

```text
ktb import [--from bmad|speckit] [--dry-run] [--cleanup] [--no-statuses] [--force] [--only PATH]...
           [--source-ref REV]...
```

Turns BMAD or SpecKit documents into records.

- `--from` names the framework. Without it, `import` detects one. It exits 2 when it finds none, or both.
- `--dry-run` lists what it would write.
- `--cleanup` also removes the framework's scaffolding and its rules block.
- `--no-statuses` keeps the built-in four statuses. Without it, a first BMAD import into a repo with no `[[status]]` takes the `Story Status` list of `sprint-status.yaml` (else BMAD's backlog, ready-for-dev, in-progress, review, done) and appends it to `ktesio.toml`; the reply's `statuses.adopted` lists them. A word the list lacks goes to `statuses.unmatched`.
- `--force` imports a checkout that is behind its upstream branch, or with a `ktb` older than the one `.ktesio/installed` names. Without it, `import` stops with exit 3 before it writes anything.
- `--only PATH` imports only the documents under that file or folder. Repeat it for more paths. It exits 2 for a path with no document, or with `--cleanup`.
- `--source-ref REV` names a commit that holds the documents, such as the tag of an archive they were restored from. Each record it writes names its document `at <commit>`: the first `--source-ref`, then `HEAD`, whose file holds the text read. Repeat it for more commits. It exits 2 for a rev that is no commit.

See [Migrate from BMAD or SpecKit](@/docs/migrate.md).

### report

```text
ktb report
```

Prints cost per merged change, release over release. No flags. See [Budgets and cost](@/docs/budgets.md#cost-per-merged-change).

### ui

```text
ktb ui [--html [--file PATH] | --json] [--all | --scope touched|all]
```

`ktb ui` opens an interactive terminal dashboard (or writes a self-contained single-file HTML dashboard with `--html`, optionally to `--file PATH`) showing `[[status]]` kanban columns, decision lineage, open assumptions, drift findings and cost trends.

- `ktb ui --html --file report.html` saves a standalone report that works offline. Review it before sharing because it contains project records.
- `ktb ui --json` writes the snapshot for scripts. Piping `ktb ui` also produces JSON. Choose either HTML or JSON.
- `--file PATH` writes the HTML output atomically to `PATH`.
- `--all` or `--scope touched|all` controls the drift check scope included in the snapshot.

### share

```text
ktb share
```

Writes this clone's routing outcomes to `.ktesio/learned/<member>.toml`. Commit the file to share it. No flags. See [Work as a team](@/docs/teams.md#share-what-routing-learned).

### tracker

```text
ktb tracker pull|push [--dry-run] [--create] [--repo owner/repo] [--fixture PATH]
```

`ktb tracker` syncs active intents (`.ktesio/intents/` `ref` and `[[status]]`) with GitHub Issues without overwriting human prose in either direction.

- `pull` reads remote issue state and status labels and restates local intents whose status changed (preserving intent prose verbatim).
- `push` updates remote issue state and managed status labels while preserving all unrelated GitHub labels and omitting `body`. With `--create`, opens issues for active intents without a `ref` and links them.
- Start with `ktb tracker pull --dry-run` or `ktb tracker push --dry-run` to preview changes. Use `--repo owner/repo` to select the GitHub repository explicitly.
- `--fixture PATH` (or `KTESIO_TRACKER_FIXTURE`) runs against a local JSON fixture instead of calling `gh api`.

### update

```text
ktb update [--dry-run] [--init] [--refresh-roots]
```

Installs the latest `ktb` the way this one was installed: brew, cargo or the release binary. When the running version was withdrawn, that may be an older one. Run inside a repo, it writes nothing there: when the repo's skills and agents are behind, it lists the files `ktb init` would change and says to run it (`repo.next`).

For binary updates, `ktb` checks the archive against `SHA256SUMS` and verifies the build provenance of both files before extraction. It needs no GitHub CLI. See [Updating](@/docs/getting-started.md#updating) for recovery steps.

- `--dry-run` previews an upgrade or rollback. It leaves the binary and repo unchanged and may refresh the version-check cache.
- `--init` also runs the new `ktb`'s `init` in the repo, on whatever branch is checked out, and lists what it changed. It also replaces files that a withdrawn version installed, which `ktb init` alone refuses.
- `--refresh-roots` verifies signed Sigstore TUF root/timestamp/snapshot/targets metadata chains (with multi-hop root rotation, rollback protection, expiry checks, and target SHA-256 verification) and updates the cached Sigstore trusted roots (`<cache>/tuf/trusted_root.json`). `ktb update` also runs this automatically if cached/embedded roots are expired or fail root trust verification.

When an install is needed, `ktb update` exits 3 and prints the steps for mise, a build in a Cargo `target/` folder or a Homebrew rollback. A dry run only previews the steps. See [Updating](@/docs/getting-started.md#updating).

### mcp

```text
ktb mcp
```

Runs the MCP server on stdio, with the nine tools. Hosts start it from the entry `ktb init` wrote. No flags.

## Exit codes

| Code | Meaning | Examples |
| --- | --- | --- |
| 0 | ok | |
| 1 | a check failed | `verify` didn't pass, `check` found an error, a task in `run` didn't pass |
| 2 | usage error. The message says what to change | an unknown option, `record` without `--title`, `import` with two frameworks and no `--from` |
| 3 | environment problem. Run `ktb doctor` | no `ktesio.toml`, a `ktesio.toml` that doesn't parse, `init` with no host found, a damaged `.ktesio/cache/index.db`, one that can't be written for a command that must, a git that can't answer `verify`, `check`, `digest`, `plan`, `accept` or `reject`, or `pack` and `recall --text` with nothing indexed, a git that hangs |
| 128 + signal | Ctrl-C (130), SIGTERM (143) or SIGHUP (129) arrived while a check ran, or during `run`; the check (its whole process group with `[verify] detach` on, the default) or the agent's process group was killed | Ctrl-C during `verify` or `run`; an MCP client that closed stdin mid-check (129) |

## Controlled work

Select one parent for linked checkouts with `ktb workflow focus INTENT`. Omit INTENT to see it. Use `ktb workflow close INTENT REF` to record why you stopped following it.

Record an external attempt, merge, prerequisite or advancing proof with `ktb workflow observe TASK KIND REF [STAGE]`. Import a single measured request as JSON on stdin with `ktb workflow usage TASK`, or import the current thread with `ktb workflow usage TASK codex`. Refresh public API rates with `ktb workflow prices TASK`. See [outcome evidence and prices](@/docs/workflow.md#record-progress-across-tasks).

At a stall in an authorized direct checkout, record the owner's one-use decision with `ktb workflow review TARGET ACTION REF` and a [JSON review](@/docs/workflow.md#review-a-paused-action) on stdin. Use a task ID for `verify` or `run`, the next intent for `goal` and the parent intent for `close`. Controlled actions require a fresh operator grant.

Use `ktb workflow progress TASK` for evidence, stalls, timing and cost. Compare receipts with `ktb workflow attempts TASK`. Check live evidence with `ktb workflow readiness TASK ACTION TARGET`. These commands are read-only.

Use `ktb workflow inspect TASK` to review scope and `ktb workflow execute TASK ACTION TARGET` for approved actions. See [the workflow guide](@/docs/workflow.md) before writes. Choose a [work item destination](@/docs/work-items.md), including none. After a timeout, [inspect verification](@/docs/verification-recovery.md) before retrying.
