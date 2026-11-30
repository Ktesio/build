---
title: "How it works"
description: "The workflow: plan, guard, run and verify, settle."
weight: 10
---

A unit of work, such as a feature, a fix or a refactor, goes through four steps:

1. **Plan:** the host model describes the tasks and the calls it would make, and Ktesio Build decides the rest.
2. **Guard:** each call is assumed, probed or asked, depending on what it costs to get it wrong.
3. **Run and verify:** each task runs on its tier, is checked, and is committed.
4. **Settle:** assumptions get accepted or rejected, and drift gets fixed.

The `ktb-build` skill walks a host through these steps. Every step is also a command and an MCP tool, so you can drive it yourself.

## Plan

`ktb plan` (MCP `plan`) takes a slice of work: tasks with their files, a check command and acceptance ids, plus the calls the model would otherwise make without asking. The input shape is in [For agents](@/docs/agents.md#plan-input). Rust decides everything else.

**A tier for each task**, from cheap signals:

- the files and lines touched: the files named exactly, or with `match` the files under the listed folders that hold that text
- the modules outside the change that depend on them, each counted once
- contracts in scope
- a test-coverage heuristic
- the task kind: a `docs` task, which changes only docs or comments, is scored by its file count alone
- risk tags: `money`, `auth`, `migration`, `public-api` and others raise the floor to balanced

Outcomes override the heuristics, as described in [Learning](@/docs/learning.md). Only scores near a tier boundary, vague tasks and tasks of unknown size go to the `ktb-triage` agent, and its verdict is cached per task kind.

**A folder is a scope, not a size.** A sweep that lists `src/` doesn't touch every file in it. Give `match` the literal text the files to change contain, and the task is sized by those files; `why` says how many of the files in scope hold it. Without `match`, or when no file in scope holds it, a folder or glob counts as one file of unknown size.

**How each task runs on this host:** a Claude Code subagent with the tier's model and effort, `codex exec --profile ktb-<tier>` when those profiles exist, or inline.

**Parallel groups:** the walking skeleton runs first and alone. After it, tasks that share no files and no dependencies run together.

**Checks are vetted, not run.** A check is meant to fail until its task is done, and it can be slow, so `plan` only reads it. It refuses the plan, writing nothing, when a check:

- doesn't parse (`sh -n`), for example a quote that the shell ate on the way in;
- runs a script from outside the repo, such as one in a scratch folder. Nobody else who runs `verify` has that file.

Softer doubts come back in `warn`, once, and don't block: an option left with an empty value (`--exclude-dir=`), an empty argument (`""`), a variable that isn't set where checks run, a command that isn't on `PATH`, another file from outside the repo, and an absolute path into this clone. A check that a re-plan leaves unchanged isn't vetted again.

**Goals are planned part by part:** for a goal with unfinished parts, `plan` refuses tasks and names the next part to plan, so commits and checks name that part. `ktb-shape` only shapes; building is `ktb-build` or `ktb run --intent`.

**Re-planning:** pass the returned `slice` to plan again, for example after answering questions or passing triage verdicts. Planning the same tasks again without `slice` re-plans the open slice instead of copying it.

A re-plan continues the slice's tasks. A task that carries the `id` of an earlier one, or has its goal, keeps that id. A done task stays done and is not changed. A failed one keeps its attempts and tier; a changed, stopped or skipped one starts over. Tasks the new plan leaves out are dropped unless they are done, and the reply names them in `dropped`.

**Amending:** to change one task, send `slice`, `amend: true` and only that task, with its `id` and the fields to change. Every other task stays as it is. A task without an `id` is added at the end. A done task can't be amended; add a task for the change.

**When a slice ends:** a slice is open while it has work left. It is done when its last task is verified, and a re-plan that adds a task opens it again. To give up on what is left, close it: `ktb plan --close SLICE` (plan input `{"slice": "slc-…", "close": true}`) drops the unfinished tasks, keeps the done ones and their commits, and closes the slice. `status` stops offering a slice that is done or closed.

Run state written by ktb 0.0.4 or earlier can hold a planned or failed copy of a task next to the task itself, left by a re-plan. `status` doesn't count such copies, and the first command that writes run state removes them: beside a done task the copies go, otherwise the one tried most stays.

## Guard: the cost of being wrong

Each call is scored on three things:

- **Reversibility:** does it touch a schema, money, auth, a public API or dependencies?
- **Direction:** does it change scope or user-facing behaviour?
- **Fan-out:** how many tasks build on it?

The score sets the policy:

| Policy | When |
| --- | --- |
| `assume` | cheap and confident |
| `probe` | uncertain but cheap: read the code first |
| `ask` | costly and uncertain, user-facing copy, or a tag in `[guard] always_ask` |
| `settled` | an active decision already answers it, and plan cites that decision |

Asks reach the person as one card with lettered options: every copy or `always_ask` one, then the costliest of the others, up to 3 in all. The card passes 3 only when the copy and `always_ask` ones alone do. The rest wait as question records, and the card names them. Each ask returns a `subject`: record the answer as a decision with that subject, and the next plan counts the call as `settled`. This is how a second feature reuses the first one's choices without being told.

**Assumptions have a leash.** Each assumed call is recorded with how many tasks may build on it: 2 for costly calls (`[guard] leash`), 50 for cheap ones. When the leash is spent, `verify` pauses only that branch until the assumption is settled.

## Verify

`ktb verify TASK` runs these checks:

1. the task's own check;
2. the repo's tests, type checks and lint: `[verify] commands` when set, otherwise the detected ones (Cargo, npm/pnpm/yarn/bun scripts, pytest when the repo configures or imports it, else unittest for `tests/test*.py`, ruff, Go, Gradle, Maven). `[verify] detect = false` runs none, for a repo whose task checks already cover them;
3. per-path rules from `[[verify.rules]]`: required test levels and coverage floors;
4. `control` records in scope.

Cargo tests are scoped to the touched crates and their dependents. With `require_ac_tests` (on by default), every acceptance check must be cited by a test as `<intent-id>#ac1`. A `docs` or `chore` task is exempt: its commit claims its checks instead. Passing commands are cached by the tree's content hash, so an unchanged tree isn't tested twice.

Each command runs through `sh` in the repo root, with `[verify] env` added to its environment, no stdin and its own process group, so a timeout ends everything it started. If a check passes in your shell and fails here, set `detach = false`: the command then runs in `ktb`'s process group, with the terminal as stdin when `ktb` has one.

**On a pass** with `--commit`, verify makes one commit per task. Its subject is the task's first line, with a Conventional Commits type when the repo's history uses them. A line longer than 72 bytes is cut where it still reads as a phrase: at its last clause break (a colon, a semicolon, a dash or an opening bracket) when it has one, else at a word, and never on a word that only leads into what was cut, such as `for` or `the`. The whole goal then opens the commit body. When a recent commit has the same subject, it adds the task's first file.

A commit on a task that is already done, such as a review fix, says so and names the files it changed: `Follow-up fix in ledger.rs: Add transfer fees`, or `fix: follow-up in ledger.rs: add transfer fees` with a type. A second fix to the same files is numbered.

These trailers follow:

- `Ktesio-Task`
- `Ktesio-Slice`
- `Ktesio-Intent`
- `Ktesio-Checks`, on a `docs` or `chore` task: the checks it meets, as `<intent-id>#ac1, ...`
- `Ktesio-Assumption`
- the tracker reference from the intent's `ref`, when `[trackers]` is set

It also stores the outcome.

**Your own message:** `ktb verify TASK --commit --message TEXT` (`-m TEXT`, or `--message -` to read it from stdin; MCP `message`) commits under your message instead: its first line is the subject and the rest the body, taken as given. The trailers above are still added, in one block with any trailers your message ends with, such as `Assisted-by:`. A message needs `--commit`, and a merge keeps the message git wrote.

**What the commit holds:** a planned task's own changes, so tasks running side by side, or two sessions in one checkout, never commit each other's work. That is every change under the task's `files` (a path, a folder or a glob), every staged path (whoever ran `git add`: staging says a file belongs), and the records its slice wrote: a record under `.ktesio/` whose id, links or supersedes name the slice's intent, one of its tasks or assumptions, or one of whose `paths` falls under the task's files. Everything else stays out, tracked or new, and verify lists it in `left_out` with a line in `flags`. When a task needed a file it doesn't name, `git add` the file and verify again: on a done task that is a follow-up commit. A follow-up covers the files of every done task in the slice, so a slice review's fixes go in on its last task. A task whose changes are all outside its files fails with "no changes" and names them. The checks run on the whole tree, so a task that needs a file it left unstaged still passes: read `left_out`. A task with no `files` commits every change. Verify stages only the task's paths, so a file another session writes while the checks run stays out too, and a commit that fails leaves the index as it was. `plan` also notes the untracked files that exist when a slice starts: those stay out unless a task lists them in `files`. Free-text verify (`ktb verify "fix the typo" --commit`) has no plan to tell old files from new ones. If the tree has untracked files, it stops before running anything and lists them: `git add` the ones the change needs, then run it again with `--tracked`, which commits tracked and staged changes and leaves other untracked files alone.

**Records alone:** when every changed file is under `.ktesio/` (a decision, a lesson, a settled assumption), verify runs none of the repo's commands. With `--commit` on a done task it commits the slice's records as `Update records for <goal>` and counts no attempt; free-text verify commits them too. A planned task whose only changes are records still fails with "no changes", unless its `files` are all under `.ktesio/`.

**Merges:** to bring another branch in, run `git merge --no-commit BRANCH`, resolve any conflicts, then `ktb verify merge --commit`. While a merge is in progress, verify checks the merged tree like any change. It fails while a conflict is unresolved: a text file both branches have is resolved once its conflict markers are gone, and any other conflict (a binary file, a file one branch deleted) once you `git add` or `git rm` the path. On a pass it concludes the merge with the message git wrote, adds no trailers and counts no attempt. The commit holds what git merged plus every tracked change made since; untracked files stay out. The review lenses cover only the files that differ from both branches: the conflicts you resolved and the files both changed. If git fast-forwards, there is no merge to conclude. Give it free text or a done task: a task that isn't done is refused until the merge is concluded or dropped with `git merge --abort`.

**On a fail**, `failure` holds the failed command and its output. Output over 40 lines is cut to the lines that say what failed: test-runner, compiler and linter failure lines with the two lines after each, then other lines that mention an error, then the last three. Lines that report a pass are never kept. The whole output is saved to `.ktesio/cache/logs/<task>.log`, and `failure` ends with that path. The file is replaced by the task's next failure and removed after a week.

It answers `retry`, then `escalate` one tier, then `stop`. A check that fails because a tool isn't installed (`command not found`, `No module named pytest`), or because it needs a clean tree (checks run before the commit, so `cargo package` needs `--allow-dirty`), answers `stop` at once with the reason: no attempt can fix either.

New changes on a task that's already done, such as review fixes, are verified and committed, but not counted as an attempt.

**Review lenses** come back with every verify. `ux` and `copy`, and the flag that asks you to confirm the copy, are raised only when a UI file changed outside its comments: a file that equals its committed version once comments, trailing spaces and blank lines are dropped doesn't count. When verify can't tell, it raises them.

## Run headless

`ktb run SLICE` drives a planned slice with no model chosen by hand. For each task, in group order, it does the following:

1. It builds the prompt from the task and its context pack. This happens in Rust and costs no tokens.
2. It runs the task on its tier through the host's CLI. That is `claude -p --model M --effort E --output-format stream-json`; `codex exec --json -c model_reasoning_effort=E` (or `--profile ktb-<tier>`); `copilot -p --model M --effort E`; `zcode -p --json`; or any command in `[run] cmd`.
3. It reads back the real token use and cost.
4. It calls `verify`. The prompt says only the task's `files` are committed and to `git add` any other file it needs; what verify left out is in the task's `left_out`.

When an attempt goes wrong:

- **A failure** retries once on the same tier, with the failure in the prompt. Then it escalates one tier. Then it stops that branch only: its work is stashed and its dependents are skipped.
- **A check no attempt can fix** (a missing tool, or one that needs a clean tree) stops that branch at once and says why.
- **A stuck attempt**, one that changes no file for `[run] stall_s` seconds, is stopped and escalates straight away. Its tokens still count.
- **A run that finishes but never exits** is ended, and its result still counts.
- **A task waiting on an assumption whose leash is spent** is paused before anything runs.

**Sessions stay inside the repo.** A headless session may not change the machine: Claude runs with a `--disallowedTools` rule and Copilot with a `--deny-tool` rule for each of `sudo`, system package managers (`brew`, `apt`, `dnf`, `pacman`, ...), global `npm`/`pnpm`/`yarn`/`pip`/`pipx`/`uv tool`/`cargo`/`go`/`gem` installs, and `rustup`, `mise` or `asdf` global changes. Codex runs in its `workspace-write` sandbox. The prompt tells every host to stop and name a missing tool instead of installing it. A custom `[run] cmd` and ZCode get only the prompt rule.

## Run a goal

`ktb run --intent GOAL --max-usd N` (or `--max-tokens N`) builds a goal unattended. It works through every unfinished intent under the goal, in the order `next` would pick them. Each intent gets one fresh headless host session on `[run] goal_tier`, so context never piles up across intents. That session follows ktb-build's unattended path: `ktb pack`, `ktb plan` taking the recommended answers (recorded as decisions tagged `unattended`), then `ktb run <slice>`. Progress is worked out again from records and git after each session.

The run stops on its own:

- when the goal is done;
- when every intent left is unfinished after its session or waits on one that is. An unfinished intent is passed over, so intents that don't depend on it still get their session; the reason lists each one with the last line of its session's reply;
- when the cap is reached: nothing new starts once the metered spend reaches it. A session that reaches it while running is asked about first (see below);
- when a call reports no usage at all, or no cost while the only cap is in USD (Codex reports tokens only, so use `--max-tokens` there), since the cap can't be enforced after that;
- after twice as many sessions as there were unfinished intents at the start.

A goal run will not start without a cap from a flag or from `[run] max_usd` / `max_tokens`. The cap counts the spend of every run of that goal, so a rerun can't start it over; `--reset-spend` stops counting the earlier runs. Every call it causes is metered in the run state: its own sessions, each attempt of the `ktb run` they start (`KTESIO_GOAL_RUN` names the run; a nested run refuses to start when it names no running goal run), and calls that were killed or timed out. A session killed at `[run] session_s` also ends the agents its nested run started. Tasks a nested run doesn't start because of the cap get the status `capped` and keep their work in the tree.

### At the cap

The run checks each session every 2 seconds, counting the usage it has reported so far. When the cap is reached mid-session, the session keeps running and the run asks what to do, on stderr and in `ktb status` (its `next`). Its nested run starts no attempt until there is an answer. Answer with `ktb run --answer WORD [RUN]` from any shell, or type the word in the terminal running the goal:

- `keep`: let the session run past the cap. Its nested attempts continue; no new session starts after it.
- `pause`: stop the session's processes (SIGSTOP, Unix only; elsewhere it kills) so you can inspect the tree. Paused time doesn't count toward `session_s` or `timeout_s`. Then answer `continue` (as keep), `redo` (end it, stash its uncommitted work and start the intent over, past the cap) or `kill`.
- `kill`: end the session. Its commits stay, and its uncommitted work is stashed as `ktb: stopped <intent> at the cap`. `stopped` says how many commits it made and the `git revert` that undoes them, so you can decide what to keep.

With no answer within `[run] cap_wait_s` (30 minutes by default) the session is paused. A session that was ended reported no usage of its own, so later runs of the goal stop as unmetered until `--reset-spend`.

The reply has `pass`, `stopped` (why it ended early), `stashes` (work of stopped tasks kept in `git stash`, when any), `steps` (one per session: `intent`, `done`, `tokens`, `usd`, `ms`, `reply`), `cap` and `spent` (across the goal's counted runs: `tokens`, `usd`, plus `usd_partial` and `unmetered` when some call reported no cost or no usage). Running the same command again resumes at the first unfinished intent. `--dry-run` lists the unfinished intents in the order they would run, assuming each one finishes, and starts nothing.

## Settle and check

- **`digest`** is the one screen to read after a build. It shows the commits built since the last digest, assumptions to settle, drift, open questions, and tokens by tier, with the planning and rolled-back shares. Tokens are what the host reported to `verify` (`tokens`). A task verified without a count gets its tier's estimate (8,000 fast, 25,000 balanced, 60,000 deep), unless it is a passing `chore` whose change is records only (bookkeeping such as counting a story done, written with `ktb` itself), which counts 0. Each tier's row says how many of its tokens are estimates (`estimated_tasks`, `estimated_tokens`). Pass `tokens: 0` (`--tokens 0`) for any other task that needed no model.
- **`accept ASM`** turns an assumption into a decision.
- **`reject ASM`** writes a "Rejected:" decision with the reason, and lists the commits built on the assumption (`git log --grep "Ktesio-Assumption: <id>"`). With `--revert`, it reverts their code in one commit and keeps every record.
- **`check`** finds drift: invalid files, broken links, two active decisions on one `subject` where neither `depends_on` the other, active records their source or title marks dropped, imported records whose document changed since (`source-changed`), intents an import before 0.0.5 cut at 20 checks (`cut-checks`), `paths` that match no file, records whose code changed after they were written, and spent leashes.

## What's left and what's next

`status` always answers with `next`: one `action`, the `cmd` for it and `why`. `status {left: true}` (`ktb status --left`) also lists what's left. Both are worked out on every call from committed data, so every clone gives the same answer, and they cost no tokens and at most two `git` processes. Matches in tracked files are cached in `.ktesio/cache/scan` under each file's blob id from the git index, so a call greps only files changed since the last one; with none changed it reads the index instead of running `git grep`. The cache never changes an answer: deleting it only makes the next call slower.

An intent's state comes from its `acN` checks and the tracked tests that cite them as `<intent-id>#acN`, and from its own status tag, which says what its source tracker or a person said of it:

| State | When |
| --- | --- |
| `done` | every check is cited (by a test, or by a commit's `Ktesio-Checks:` trailer) and every intent it depends on is done. Without checks: a commit carries its `Ktesio-Intent:` trailer, or, for a goal, all its parts are done. Or it is tagged `status-done` |
| `held` | not done and tagged `status-on-hold`. It is never `next`, nor is an intent that waits on it. `left` lists held intents last and counts them in `held` |
| `doing` | some checks are cited, a commit carries it, a part is done, or it is tagged `status-in-progress` |
| `todo` | none of that yet |

Import writes those tags from the tracker. To change one, restate the intent: `ktb record intent --supersedes ID --state open|in-progress|on-hold|done` writes the same intent (title, body, links, paths, ref, source and other tags) with that status tag, under a new id. A tool call does the same by recording the intent again with `supersedes` and the tag. A restated intent is the same intent: while its body is unchanged, the tests and trailers that cite the old id still count for it, and a `depends_on` link to the old id follows to it, so a goal keeps its part. A rewrite with another body starts from nothing. Three things to know: the restated intent is dated today, so it builds after older ones; holding a goal does not hold its parts, so hold the parts; and when an imported intent's document changes, the next import supersedes the restated record with the tracker's status. To drop an intent, supersede it with a decision that says why.

Build order walks each goal's `depends_on` links in order, parts before the goal. `next` is, in order of preference:

1. answer a goal run's open cap question (`ktb run --answer ...`), from this clone's run state;
2. fix invalid record files, if any;
3. resume the newest open slice that still has planned tasks (`ktb run <slice>`), from this clone's run state; its `why` names `ktb plan --close <slice>` for when that work is done or dropped;
4. build the first unfinished intent whose dependencies are done, preferring one already started (`/ktb-build <id>`);
5. once every intent is done or on hold: answer open questions, settle assumptions, then shape the next goal. `why` says how many are on hold.

A repo with no intents, such as a brownfield repo right after `ktb init`, gets `ktb import` when it has a BMAD or SpecKit source, and otherwise `ktb-shape "what's left"`. `left` then reports what the tree itself shows, from tracked files (the same cached scan):

| Signal | Matches |
| --- | --- |
| `marker` | `TODO`, `FIXME`, `XXX`, `HACK`, `todo!(`, `unimplemented!(` |
| `skipped-test` | `#[ignore]`, `@pytest.mark.skip`, `@unittest.skip`, `@Disabled`, `@Ignore`, `it.skip(`, `describe.skip(`, `test.skip(`, `xit(`, `xdescribe(`, `t.Skip(` |
| `unchecked` | `- [ ]` items in Markdown, except in templates |

Markers and skipped tests count in code only, not in docs folders, Markdown or text files, changelogs, READMEs or man pages. Each signal has a count and up to five locations. `left` also names the release files the repo lacks (README, LICENSE, CHANGELOG, CI) and a spec source to import. `.ktesio/` and the installed skill folders are not scanned. At most 20 unfinished intents are listed. `total` counts them all, and when some are left out `more` counts those after the list and `page` says which are shown (`1-20 of 45, next skip 20`): `status {left: true, skip: 20}` (`ktb status --left --skip 20`) lists the next 20.

## Import from BMAD or SpecKit

`ktb import` turns BMAD documents and SpecKit documents (`.specify/`, `specs/*/`) into records. BMAD folders come from BMAD's own config (`output_folder`, `planning_artifacts` and `implementation_artifacts` in `_bmad/bmm/config.yaml`, `_bmad/config.toml` or `_bmad/core/config.yaml`; `devStoryLocation` in v4's `.bmad-core/core-config.yaml`), else `_bmad-output/`, plus `docs/`. When the config names no folder, as after `--cleanup` removed it, import also reads the folders its live BMAD records came from, so a later edit to a story still reaches its record. The reply's `folders` lists what it read, and `ktb doctor` shows the folders the config resolves to.

| Source documents | Become |
| --- | --- |
| specs, PRDs, epics, stories | intents with `acN:` checks |
| BMAD deferred-work entries (list items, and paragraphs that open with bold text, not one whose bold lead names the list after it by a range: `**NITS — N1..N6**` before `- **N1** …`) | intents tagged `deferred`: done when struck through or holding `CLOSED`, `RESOLVED`, `LANDED`, ✅, or a mark set off by a bracket, dash or comma: `APPLIED` in capitals, or `not deferred` (`(APPLIED in 6.3, not deferred)`), not a phrase such as `NOT APPLIED`; history, as a dropped story is, when the title's mark says given up or moved elsewhere (`SUPERSEDED …`, `MOVED to 6.9`) |
| architecture, ADRs, plans, research, the constitution | decisions |
| BMAD change proposals and course corrections | one decision each |
| `_bmad/custom/*.toml` overrides | one decision per table |
| answered clarifications | decisions |
| `[NEEDS CLARIFICATION]` markers | questions |
| API contracts | contracts |

- **Checks** come from list items, `AC1 …` sub-headings, `**AC1 — …**` paragraphs and `Given …` paragraphs under acceptance, criteria, requirement, success and outcome headings or bold labels such as `**Acceptance Scenarios**:`. Wrapped lines stay with their item. `### FR-1 …` requirement headings (also `NFR`, `REQ`, `SC`) are checks too: the heading and its first paragraph, then each bullet in its body (a PRD's consequences, not bullets under a label of notes such as `**Out of scope:**`, nor in a code fence) and each quoted `> *(Amended …)*` note as `FR-1: …` or `FR-1: Amendment: …` with its line. A heading or label with the word `NFR` or `NFRs` is an acceptance heading. Every check is kept, and a source `AC<n>` keeps its number, so `AC0` is `ac0`. A check over 240 characters is cut and names its line.
- **Large documents**: when a document's checks would take its intent past 6 KB (a record holds 8 KB), each section that holds checks becomes an intent of its own tagged `part`, a requirement heading being one section, and the document's intent `depends_on` them. `ktb status` then walks the parts in order. A check without a source number is numbered from `ac1` within its part.
- **Epics**: each `## Epic N:` section of an epics file is an intent that `depends_on` every `### Story N.M:` inside it. A story whose number names a story file (`1-2-…`, `story-1.2`, `1.2.story`; `Story 1.2a` and `1-2a-…` are 1.2a, `Story 1.2.1` and `1-2-1-…` are 1.2.1, never 1.2 or 1.21; a file named after the story (number and title slug, or tracker key) is its file too) or a quick-flow `spec-N-M-…` is that file's intent, and a file written later supersedes the section's record. Any other becomes an intent from its section, tagged `story`, with the tracker's status for its number and title, and checks from its acceptance block (else its own text before any sub-heading): one per `**Given**` block, else per bullet (sub-bullets joined on), else per paragraph, each naming its line. A dropped story arrives as history and its epic does not wait on it; the story's own mark wins over the tracker: `not pursued` opening its title (also after a `KEY:`) or, in capitals, after an arrow or ending it after a dash or colon, a status word in capitals opening or ending it (`DROPPED`), one in capitals saying the work went elsewhere, opening it or after an arrow (`MOVED to 4.1`, `HANDED TO 4.2`, `CHARTERED as 5.1`), a bracket holding only a status (`(superseded by 9.5)`), or a `Status:`, `Resolution:` or `Resolved` line before its first sub-heading. Story sections are not part of the epic's own text, and a tracker key whose story is only a section counts as matched. An intent without a `source` titled `KEY-1.2a:` stands for story 1.2a, never 1.2; a superseded intent stands for none.
- **Build state** becomes a tag: `status-open`, `status-in-progress`, `status-on-hold` (hold, blocked, paused, parked), `status-done` or `status-dropped`. `status` reads it: a done story is done, a held one is never `next` (see [What's left](#what-s-left-and-what-s-next)). It comes from the file's YAML front matter or `Status:` line, else BMAD's `sprint-status.yaml` (keyed by file name) or SpecKit's `tasks.md` checkboxes. `recall --full` shows tags.
- **ADRs** are read from any `adr`, `adrs`, `decisions` or `decision-records` folder. `Status: Superseded by ADR 0004`, or a `Supersedes:` line that names only ADRs, links the records; a partial one ("ADR 0001 only for X") stays as text.
- **A tracker behind the code**: `tracker.merged` lists each story the tracker has not marked done that a merge on HEAD names since the tracker was first committed (a squash merge `… (21-5) (#398)`, or a merged branch `…/21-5-…`) and no later revert took back, with its status and the commit. Statuses still come from the tracker: update it, or restate the intent with `ktb record intent --supersedes ID --state done`.
- **Dropped documents**: a spec, PRD or story whose status says superseded, cancelled, rejected, deprecated, not pursued or the like arrives as history. One decision tagged `history` supersedes its intent and everything imported with it (for SpecKit, the feature's plan, research, data model and contracts), so `recall`, packs and `status` leave them out. Mark the document live again and the next import brings it back. `ktb check` warns (`dropped`) about any other active record whose status tag says the same, such as a rejected ADR, and about an active intent whose title marks it given up by the rules for a story heading, such as `Story 8.4: Points — SUPERSEDED`, read after a deferred entry's `Deferred: ` prefix too (`Deferred: HANDED TO 12.6`). An intent that is done (see [What's left](#what-s-left-and-what-s-next)) gets neither warning, and when the ledger marks a deferred entry given up, a re-import leaves the entry's done record as it is (one tagged dropped gets only the history record).
- **Story folders**: a file the tracker does not list is imported only if it reads like a story (a `Story` heading or acceptance criteria). A story file matches its tracker key by name, else by the longest key of its `N-M-` number that BMAD cut at 64 characters and that starts its name, else by the one key its name starts (a quick-flow `spec-N-M-…` named by a shorter slug), else, if it reads like a story, by the one key with that number. A key another file beside it is named after is not taken. The reply lists `skipped` files, tracker keys without a file, story files without a key, and `stale` records: ones an earlier import made from a file now skipped or a section its file no longer has.
- **Both frameworks** in one repo: `ktb import` without `--from` exits 2 and names each with its counts and newest date.
- **An old checkout**: when HEAD is behind its upstream branch (as the last fetch left it; nothing is fetched), `ktb init` and a dry run name it in `behind` (`commits`, `upstream`) and a warning, and `ktb import` stops with exit 3 before writing anything: pull, or pass `--force` to import the checkout as it is. A branch with commits of its own on top (`ahead`) gets the warning only. The same holds for an older ktb: when `.ktesio/installed` names a newer one, a dry run (and an import with `--force`) names it in `newer` and a warning, and `ktb import` stops with exit 3 (`ktb update`, or the mise pin, or `--force`), since an older ktb may import otherwise than the dry run a newer one showed. An import by the same ktb writes what its dry run reported.
- **After a ktb update** in a repo migrated earlier, run `ktb import --from bmad --dry-run` first: a newer import may read what an older one left out. An `epics.md` story with no file that a live intent written by hand (one with no `source`) already stands for is not imported: the reply lists it in `matched` (`story`, `id`), its epic depends on that intent, and the intent is left as it is. The intent stands for story `N.M` when its title opens with that number (`N.M:`, `Story N.M`, `KEY-N.M:` with an upper-case key; `N.M1` or `N.M.1` is another number) and shares a word with the story's title, or when its `ref` names the story (`path#Story N.M`, `KEY-N.M`, the tracker key). A title or `ref` naming another number, or a `ref` to another file, rules it out, and unless the `ref` names the epics file no other epics file may write the number. Copies an earlier import made stay its records: retire them with one decision tagged `history` that supersedes each, and the next import moves each epic onto the hand-written intent. A deferred-work entry is left the same way to the one live intent with no `source` whose `ref` or body names the ledger file and whose title or body holds the entry's bold lead or first line (at least four words); it is listed in `matched` as `path@key`. Two such intents for one entry, or one for two entries, and the entry is imported as before.
- **Some documents only**: `ktb import --only PATH` (repeatable) imports only the documents under those files or folders, and exits 2 for a path with none or with `--cleanup`. A link to a document left out that has no record yet is missing, so the next full import writes that record again with it.

Each record keeps its `source`, so a re-import skips what it already has and supersedes what changed. For each `changed` item, a dry run and the import give `changes`, what differs from the record it supersedes: `links_added` and `links_removed` (`depends_on` ids, or `path@key` for a record not written yet), `relinked` (linked records rewritten too), `revives`, `moved` (the old `path@key`), `checks_added` and `checks_removed`, `tags_added` and `tags_removed`, `title`, and `body` (the text outside the checks) or `lines` when only line numbers moved. Checks and text are read without `acN:` and `(line N)`. Each list holds five at most and `more` counts the rest per list. The text output gives it in one line under the item (`source hash only` when nothing else differs). A record it would write exactly as the live one reads (kind, title, body, tags, links) is `same` even when the hash in `source` differs, and nothing is written. The path in it is the file's real path in the repo: a document read through a symlink (a `_bmad-output` link to `docs/_bmad`, say) is recorded where git holds it, and the reply's `links` names each symlink as `name -> real path`. A link that leads out of the repo has no such path: its records keep the link's name and `links` says `(outside the repo)`. A file that moved (a renamed output folder, a removed symlink) supersedes its old record too; a match on the file name alone also needs the same title. If that old record was already superseded, the document stays settled under its new path and is not imported again. An ADR superseded by a later one stays superseded on every re-import. `--cleanup` removes only the framework's scaffolding: under `_bmad/`, `_config/`, BMAD's config files and the folders whose files its install manifest lists (with no manifest, only BMAD's module folders). `_bmad/custom/` (unless it holds only BMAD's commented template) and everything else are reported as `kept`. Host folders lose the framework's entries (`bmad*`; SpecKit's `speckit*`), `.opencode/commands/` included. A dry run (`ktb import --cleanup --dry-run`) and the cleanup itself list `references`: tracked files outside the scaffolding that still mention a path it removes, such as a `package.json` script or a CI step, real uses first, code and config before Markdown; `comments` names those that mention it only on comment lines of their kind, such as a `#` note in `.gitignore` (an ignore rule, a shebang or an `#include` is a real use).

Between imports a record keeps the text it was imported with. `ktb check` reads the documents again the same way, writing nothing, and warns `source-changed` for each one whose records no longer match it (a hash alone is no difference): the finding names the records and the `ktb import --from ...` that supersedes them. It is one finding per document, in both scopes, and a document or section that no longer exists gives none. `digest` lists it with its other drift lines.

Imports before 0.0.5 kept the first 20 checks of a long intent and ended them with `(N more in <path>)`. `ktb check` warns `cut-checks` for each live intent imported from that document that still has the line, in both scopes, naming the document: import it again and every check comes back, in part intents when they don't fit one record.

If `AGENTS.md` or `CLAUDE.md` has a BMAD (`<!-- bmad:context -->`) or SpecKit (`<!-- SPECKIT START -->`) block, `ktb init` writes a Ktesio Build block that defers to it, the MCP instructions say the same, and `ktb doctor` shows a `rules conflict` row. `ktb import --cleanup` removes that block (`rules_block` in the reply names the files) and rewrites the Ktesio Build block with the normal rules. A block with no end marker is left and named in `rules_open`: delete it by hand, then run `ktb init`. A session that started under the old block is told in its next tool reply, and in every `status` after it, since a host reads the instructions only once. `ktb init` hints at a BMAD or SpecKit layout only until it is imported. `ktb verify` fails a task that removed the Ktesio Build block from `AGENTS.md`.
