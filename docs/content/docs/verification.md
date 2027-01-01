---
title: "Verification and review"
description: "What verify runs, what its commit holds, how failures are handled, how merges and review work, and how reject reverts code."
weight: 28
extra:
  group: "concepts"
---

`ktb verify` (MCP `verify`) decides whether a task is done, and commits it when it is. Read this page when a commit left a file out, when a check passes in your shell and fails here, or when you need to merge a branch or review a slice.

```sh
ktb verify tsk-… --commit
```

The reply's fields are listed in [Verify output](@/docs/agents.md#verify-output).

If a [focused outcome](@/docs/workflow.md#review-a-paused-action) stalls, a direct verification pauses before creating an attempt or launching checks. Inspect `ktb workflow progress TASK` and the current receipt. An approved review covers one action. It cannot change a previous stop.

## What verify runs

`ktb verify TASK` runs these, in order:

1. the task's own `check`;
2. the repo's tests, type checks and lint: `[verify] commands` when set, otherwise the detected ones;
3. per-path rules from `[[verify.rules]]`: required test levels and coverage floors;
4. `control` records in scope.

Detected commands cover Cargo, npm, pnpm, yarn and bun scripts, pytest when the repo configures or imports it (else unittest for `tests/test*.py`), ruff, Go, Gradle and Maven. Cargo tests are scoped to the touched crates and their dependents. `[verify] detect = false` runs none of them, for a repo whose task checks already cover them. A configured command can name the paths it covers, so it runs only for a change under them: see [What a command's paths leave out](#what-a-command-s-paths-leave-out).

With `require_ac_tests` (on by default), cite each acceptance check in a test as `<intent-id>#ac1`. The number must match exactly. For example, `#ac10` does not cite `ac1`. A `docs` or `chore` task claims its checks in a `Ktesio-Checks` commit trailer instead.

Before repository commands start, `verify` checks the working tree for missing references and reports the missing IDs and relevant changed paths. The assigned check runs first so it can generate test references, even when repository commands run in parallel. A missing reference fails the attempt under the usual retry limits.

After controls finish, `verify` runs one `git grep` for all of the task's checks. If a control removes the only citation for a check, verification fails.

Both `verify` and `status` ignore citations under the four top-level folders `.ktesio/`, `.agents/`, `.claude/` and `.codex/`, even with `GIT_LITERAL_PATHSPECS=1`. Inline tests and scripts count, even under paths listed in `[index] skip`.

`status` reads tracked files. `verify` also searches untracked files that Git doesn't ignore. If the only citations for a required check are in changes the commit would leave out, `verify --commit` pauses and names them. This includes files present before planning and files the checks create, edit or stage. The citation requirement also applies to prose and build output, even when the separate search for added lines skips them. Stage the test with `git add` and verify again.

Verify runs each applicable `coverage_cmd` every time it reaches the coverage checks. A timeout or nonzero exit blocks the commit even if the command printed `99%`. On success, the last whitespace-separated word ending in `%` must give a finite value from 0 to 100 inclusive and meet or exceed the floor. With an 80% floor, `files 50% total 80%` passes. If the output exceeds 5 MiB, verify reads only complete words in the final 4 MiB. Print the total at the end. A missing percentage or a malformed total such as `files 99% total ?%` fails.

Other passing commands are cached by command, Ktesio Build version, environment including configured overrides, and tree content. The tree hash comes from HEAD, `git diff --raw` against it and each changed file's bytes, with external diff tools and textconv off, so a repo's `diff.external` never runs and a large change costs no patch text. A linked worktree of this repo kept inside it (`.claude/worktrees/`) is another checkout and not part of the hash, so a check should not read it: exclude that folder from a test runner or linter that takes in the whole tree. A changed submodule, an untracked repo of its own inside this one, a changed file verify can't read and a diff git can't give run the checks uncached. In a folder with no git repo every check runs each time, and `--commit` flags that nothing was committed.

When git can't answer at all (a checkout it calls unsafe, no git on `PATH`, a worktree whose repo is gone), verify stops with exit 3 and git's own words, with or without `--commit`. Nothing passes from the cache, nothing is committed and no attempt is counted: fix git and verify again. For another user's checkout and a broken macOS developer path, the error ends with the command that fixes it; for a missing git, with what to install. `check`, `digest`, `plan`, `accept` and `reject` stop the same way. So does a git read that hangs, in a `core.fsmonitor` hook or on a network mount: it is stopped after 45 s (`KTESIO_GIT_TIMEOUT_S`), hooks included, and the MCP server answers the next call. A single git read that fails part way, such as the staged paths, stops it the same way.

An inherited `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_COMMON_DIR` or `GIT_OBJECT_DIRECTORY` that points at another repo or worktree is refused with exit 3: the commit would land there, or be made from its index. So do `sync`, `run`, the reverts of `reject` and `plan --close`, and any command over a cache this machine has not checked yet. The case to know is a hook: `git commit -a` gives its hooks the full path of its own index, so a hook that runs `ktb verify` in another repo must unset it first. The ones git sets for a hook of this checkout work, with one exception: in a linked worktree git sets `GIT_DIR` alone, so when `ktesio.toml` sits in a subfolder of the repo, set `GIT_WORK_TREE` to the top of the worktree in the hook, as the error says.

Before anything runs, verify stops in three cases:

- A task that builds on an assumption whose leash is spent answers `pause`. Settle the assumption first. See [The leash](@/docs/planning.md#the-leash).
- A rebase, cherry-pick, revert or stash pop that stopped half way answers `pause`. See [Rebases, cherry-picks and stash pops](#rebases-cherry-picks-and-stash-pops).
- A task that removed the Ktesio Build block from `AGENTS.md` fails.

After the checks pass, a commit held over changes it would leave out also answers `pause`. See [What a commit holds](#what-a-commit-holds).

To force all repository lanes on an ordinary code change, set `full = true` under `[verify]` or run with `KTESIO_RECHECK_ALL=1`. This clears all previous passes from the local check cache before running and disables cache reuse and automatic Cargo package narrowing. Checks under a controlled grant see an empty `KTESIO_ACTIVE_ACTION` value so a fresh approval alone does not invalidate a pass. Records-only handling, mandatory checks and commit rules still apply. Use this when tools or inputs outside Git change, and compare with a full run before narrowing a lane.

## What a command's paths leave out

A `[verify]` command written as `{ run = "…", paths = […] }` ([Commands with paths](@/docs/configuration.md#commands-with-paths)) runs when a file that differs from HEAD is under one of its paths. Every change in the tree counts, not only the task's own: new and deleted files, the old place of a renamed one, and another session's edits.

Set `graph = true` on a command or under `[verify]` to include files that depend on a changed file, even through intermediate imports. For example, a change to a shared parser can trigger a check scoped to its callers in `web/`. Run `ktb sync` to keep the graph current. If the graph is missing or stale, all commands that use it run.

All commands run, whatever their paths, when:

- the task has no changes, such as a `check` task after a merge;
- verify can't tell what changed: no git repo, a changed submodule or nested repo, a file it can't read, or a `ktesio.toml` that isn't at the top of its checkout;
- a change can reach every command: a file at the top of the repo that isn't a document (`ktesio.toml`, `package.json`, `Cargo.toml`, a toolchain pin), anything in `.cargo/` or `.config/`, or a lockfile in any folder.

A command left out is named in `flags` (`not run, as no change is under their paths …`, with the first five and how many more) and is not cached as passed. One that the task's `check`, a `[[verify.rules]]` level or a control also asks for still runs.

Verify looks at the change on top of HEAD. A commit made by hand without its checks is not looked at again by the next verify, so keep CI running every command.

## How commands run

By default commands run in sequence. Set `parallel = true` under `[verify]` when checks can run independently. Results still appear in command order. Keep the default if one command uses another’s output or both write to the same directory. This setting is separate from [running tasks in parallel](@/docs/run.md).

Each command runs through `sh` in the repo root, with `[verify] env` added to its environment, no stdin and its own process group, so a timeout (`[verify] timeout_s`) ends everything it started.

That group never sees the terminal's Ctrl-C, so `ktb` passes it on. Ctrl-C, SIGTERM or SIGHUP while a check runs kills the check's whole group, and `ktb` exits with 128 plus the signal (130 for Ctrl-C). Under `ktb run`, the run records no outcome for that attempt and settles its own state before it exits (see [Run](@/docs/run.md#when-an-attempt-goes-wrong)). Over MCP, a client that closes stdin while a check runs has the same effect: the server kills the group and exits 129. A client that sends `notifications/cancelled` for a running `verify` gets its check's group killed too, and the verify replies with a cancelled error instead of an outcome and commits nothing (see [Hosts](@/docs/hosts.md)). A check that passed keeps what it left running in the background. With `[verify] detach = false` only the check's shell is killed, so what it started may run on. Windows has no process groups: there a timeout, a cancel, or a client that closes stdin, ends the check's whole process tree with `taskkill /T /F`, whatever `detach` says. A signal `ktb` was started ignoring, as under `nohup`, stays ignored.

If a check passes in your shell and fails here, set `[verify] detach = false`. The command then runs in `ktb`'s process group, with the terminal as stdin when `ktb` has one.

## Report drift in GitHub Actions

After checkout, add this step to a job with `ktb` on its path. It writes the [check report](@/docs/cli.md#check) to the job summary without posting a comment.

```yaml
- uses: Ktesio/build/.github/actions/ktb-check@v0.0.43
  with:
    comment-pr: "false"
    scope: all
```

Use `scope: touched` for the default scope. To update a pull request comment, enable `comment-pr` and give the job a token with permission to comment. For a local preview, run `ktb check --scope all --format markdown`.

## Commit rules

On a pass with `--commit`, verify makes one commit per task. Nothing is committed on a fail.

- **Subject:** the first line of the task's goal, with a Conventional Commits type when the repo's history uses them.
- **Long lines:** a line longer than 72 bytes is cut where it still reads as a phrase. That is its last clause break (a colon, a semicolon, a dash or an opening bracket) when it has one, else a word. It never ends on a word that only leads into what was cut, such as `for` or `the`, nor inside a code span, bracket or double quote: the cut ends before the one it would leave open, or, when that leaves too little, drops the mark that opened it. The whole goal then opens the commit body.
- **Same subject twice:** when a recent commit has the same subject, verify adds the task's first file.
- **Follow-up fixes:** a commit on a task that is already done, such as a review fix, says so and names the files it changed when one or two did: `Follow-up fix in ledger.rs: Add transfer fees`, or `fix: follow-up in ledger.rs: add transfer fees` with a type. With more, it names none: `Follow-up fix: Add transfer fees`. Records it holds with other files are counted after them, `Follow-up fix in ledger.rs and a decision: Add transfer fees`, and listed by id and title in the body. A second fix to the same files is numbered. The body says the goal is the done task's, not what this commit changed. Pass `--message` to say what it changed. A follow-up is verified and committed, and it does not count as an attempt.

Verify also stores the outcome that [routing learns from](@/docs/routing.md#how-routing-learns).

- **Commit time limit:** `git commit`, its hooks and signing included, may take `[verify] commit_timeout_s` seconds (300 by default; the checks' `timeout_s` does not apply). Past it, on Linux and macOS, git gets SIGTERM, so it removes `.git/index.lock`, then SIGKILL 2 s later. When `ktb` has no terminal on stdin or stderr, as under MCP, the signals go to git's whole process group, so its hooks are stopped too, even one that ignores SIGTERM. With a terminal only git is signalled, so a passphrase prompt can still read it, and a hook git started may keep running. On Windows git is killed outright. There, or when git needed SIGKILL, verify removes an `index.lock` made after git started. Verify then errors naming the setting, with the index as it was, and the session takes the next call. If HEAD can't be read afterwards, the error says the commit may have landed and the index is left alone. A hook that hangs after the commit is made (`post-commit`) leaves the commit in place, and `flags` says whether the hook was stopped. Commit input and output go to private temp files, so a hook's leftover background process can't hold verify. Revert commits from `reject --revert` and `plan --close --revert` have the same limit.
- **State after the commit:** the outcome, the task's status and attempts, the assumptions it used and its slice's status are written in one transaction once the commit lands, so a crash leaves all of them or none. When none landed, verifying the task again with nothing left to commit finds its own commit on HEAD by its `Ktesio-Task:` trailer (not a revert commit, not a follow-up to it, and not one a `Ktesio-Reverted:` trailer or a plain `git revert` names) and marks it done from that: `pass` with that commit's `sha`, nothing run, no attempt counted, one outcome for the sha at most, the task's `review` lenses, and a `healed:` line in `flags`.

## What a commit holds

A planned task's commit holds that task's own changes: its files, its slice's records and whatever is staged. A file that another task or session writes but doesn't stage stays out.

In the commit:

- every change under the task's `files`, each a path, a folder or a glob;
- every path staged when verify starts, whoever ran `git add`. Staging says a file belongs, unless a task in its parallel group that isn't done names it: then it is that task's;
- the records its slice wrote. A record under `.ktesio/` is the slice's when its id, links or supersedes name the slice's intent, one of its tasks or one of its assumptions, or when one of its `paths` falls under the task's files.

Everything else stays out, tracked or new. Verify lists it in `left_out`, with a line in `flags`.

- **A file the task needed and didn't name:** `git add` it and verify again. On a done task that makes a follow-up commit.
- **Moved files:** a staged move (`git mv`) counts by its new name and takes the old one's deletion with it. A move that isn't staged, its new file noted with `git add -N` or not, is two changes: the old path and the new one.
- **Files no longer tracked:** after `git rm --cached` on a task's file that stays in the tree, the commit removes it when an ignore rule covers it. Without one the file is the task's like any other and stays tracked. While a sibling has changes staged git can't commit such a removal apart: verify says so and commits nothing.
- **Follow-ups:** a follow-up covers the files of every done task in the slice, so the fixes from a slice review go in on the slice's last task.
- **No changes:** a task whose changes are all outside its `files` fails with "no changes" and names them.
- **Check tasks** can finish without a commit when nothing changed. All required checks must pass and at least one applicable command must succeed. A repo command, rule, control or cached pass on this tree counts even when the task has no `check` of its own. A detected `cargo test` runs for the whole workspace. If nothing runs or all you have are failed warnings and shell placeholders (`:`, `true`, `exit 0` or comments), verify answers `stop` without retrying. [Amend the task](@/docs/planning.md#amend-one-task) to give it a check or set `[verify] commands`. A `check` task with changes follows the usual commit rules. Other task kinds still fail when nothing changed.
- **Checks see the whole tree:** they run on every change, the left-out ones too. So with `--commit`, a change the commit would leave out holds it when it is tracked, when it is a file new since the slice was planned that the commit's own lines name as a path or module, as an import does (`'./rowset'` or `from rowset` for `rowset.ts`, the folder of an `index`, `mod`, `lib`, `main` or `__init__` file; four characters or more), or when it cites one of the task's checks (`int-…#acN`). Prose, images, logs and build output (`dist`, `build`, `out`, `target`, `coverage`) count for neither. Verify answers `next: pause`, names the changes, counts no attempt, and gives the message for a hand commit. `git add` the ones that are the task's work and verify again; a check that passed with the same command is not run again. A change that is another session's holds the commit until that session commits it, or until you commit by hand. A record, a new untracked file nothing of the commit names, and a file of a task in its parallel group that isn't done don't hold it. A commit of records alone is held only by a change citing its checks. `ktb run` verifies a group's tasks one after another, so there an edit to a later sibling's file goes unheld.
- **No `files`:** a task with no `files` commits every change.
- **Files the checks write:** an untracked file that wasn't there when verify started, such as a report or a snapshot a check wrote, is in no commit. It stays untracked: `git add` it when it belongs, or ignore it. A new file they remove, such as a lock file, is simply not in the commit.
- **Other sessions:** verify stages and commits only the task's paths, so a file another task or session writes or stages while the checks run stays out. What they staged stays staged, and `left_out` names it. A commit or a staging step that fails unstages only what the attempt staged, and puts back what it found partly staged or marked with `git add -N`: a path someone else staged meanwhile stays staged, and git keeps its cached file stats, so the next `git status` hashes nothing again. When another git holds `.git/index.lock`, such as a sibling's commit and its hooks, verify waits for it: about 3 s for staging, 10 s for the commit. A lock that stays, such as one left by a crash, ends in an error that names the file. If the commit gave up on the lock, verify tries to restore the index once instead of waiting, so a sibling commit that lands later is not undone in the index; the error says when the index was not restored.
- **Git index:** verify, `check` and `digest` list the tree's changes with one `git status`, which writes back the file stats it refreshes when `.git/index` is free, as a shell prompt's `git status` does. A fresh clone's files are then hashed once, not on every verify. With `GIT_OPTIONAL_LOCKS=0` set, git leaves the index alone.
- **Old untracked files:** `plan` notes the untracked files that exist when a slice starts. They stay out unless a task lists them in `files`.
- **Tool droppings:** an untracked `node_modules`, `__pycache__`, `.pytest_cache`, `.DS_Store` or `*.pyc` that git doesn't ignore is never staged by verify. `left_out` names each one once, a folder or link by its own path. A `node_modules/` rule in `.gitignore` matches only a folder: write `node_modules` to ignore a link by that name too.

Free-text verify, such as `ktb verify "fix the typo" --commit`, has no plan to tell old files from new ones. If the tree has untracked files, it stops before running anything and lists them. `git add` the ones the change needs, then run it again with `--tracked`, which commits tracked and staged changes and leaves other untracked files alone. New records under `.ktesio/` need no `git add`: they go in.

## Commit trailers

Verify ends each task commit with these trailers:

| Trailer | Value |
| --- | --- |
| `Ktesio-Task` | the task id. Free text has none, so its commit has no such line |
| `Ktesio-Slice` | the slice id, likewise left out for free text |
| `Ktesio-Intent` | the intent the slice delivers, when it has one. A free-text commit of records alone names the one intent they all are or link to, when that intent has checks and was committed before |
| `Ktesio-Checks` | on a `docs` or `chore` task: the checks it meets, as `<intent-id>#ac1, ...` |
| `Ktesio-Assumption` | one line for each assumption the task builds on |
| `Ktesio-Review` | on a slice's commits, the review lenses of the reply, as `correctness, adversarial, consistency`: the lenses to review the slice with, not a review that ran |
| `Ktesio-Reverted` | on a revert made by `ktb plan --close SLICE --revert` or `ktb reject --revert`: the short shas of the commits it undid |
| `Ktesio-Warn` | one line for each `warn` control that failed, by id. A merge gets it too, in the trailer block git's message ends with. See [A test red by design](#a-test-red-by-design) |
| the tracker reference | the intent's `ref`, when `[trackers] trailers = true`. The line is `Refs {ref}` unless `[trackers] trailer` sets another format |

When squashing commits, leave a blank line after the subject or body and keep the trailers together in the final paragraph. AI credits such as `Assisted-by:` and `Co-Authored-By:` and the configured tracker line can share that paragraph. A sign-off beside prose does not make the paragraph count. Subjects, fenced examples and earlier paragraphs supply no build evidence. Give each task, intent and assumption its own trailer line with the exact ID and no extra text.

With `trailer = "{ref}"`, a reference containing spaces, such as `docs/prd.md@FR-56: Refunds`, must match the `ref` of an intent named by a `Ktesio-Intent:` trailer in that paragraph.

- `digest` lists a commit once under its first valid `Ktesio-Task:` ID. It keeps all valid `Ktesio-Assumption:` lines in order. Free-text commits without a task stay out of the list.
- For each assumption, `digest` counts the commit once and `reject` lists it once, even when the same ID appears twice.
- `status` reads `Ktesio-Intent:` and the checks claimed by docs and chore tasks in `Ktesio-Checks:`. It names a branch's slice and its review lenses from `Ktesio-Slice:` and `Ktesio-Review:`.

A revert made by `ktb reject --revert` carries `Ktesio-Rejected`, `Ktesio-Decision` and `Ktesio-Reverted` instead. See [Reject and revert](#reject-and-revert). A revert made by `ktb plan --close SLICE --revert SHA` carries `Ktesio-Slice` and `Ktesio-Reverted`, the short shas it reverted, comma separated; `status` and `plan --close` skip such a commit as slice work, and a commit it names is no longer listed as the slice's. See [Back out what a slice committed](@/docs/planning.md#back-out-what-a-slice-committed).

## Your own commit message

```sh
ktb verify tsk-… --commit --message "fix(pay): round fees half up"
```

`--message TEXT` commits under your message. The short form is `-m TEXT`, `--message -` reads the message from stdin, and the MCP field is `message`. Its first line is the subject and the rest is the body, taken as given. The trailers above are still added. They follow your trailers in the same paragraph when Git recognizes the block and it contains only supported lines, such as `Co-Authored-By:` or `Closes #193` beside a sign-off. Otherwise they start a paragraph of their own. A message needs `--commit`. During a merge it replaces the message git wrote, and the only trailer is `Ktesio-Warn`.

## Records-only commits

When every changed file is under `.ktesio/` (a decision, a lesson, a settled assumption), verify runs none of the repo's commands.

- With `--commit` on a done task, it commits the slice's records under their titles, `Record a decision: <title>` (or `docs(records): <title>` with Conventional Commits), lists each record's id and title in the body, and counts no attempt.
- Free-text verify commits them too.
- A planned task whose only changes are records still fails with "no changes", unless its `files` are all under `.ktesio/`.

## Merges

To bring another branch in:

```sh
git merge --no-commit BRANCH
# resolve any conflicts
ktb verify merge --commit
```

While a merge is in progress, verify checks the merged tree like any change.

- **Conflicts:** verify fails while one is unresolved. A text file both branches have is resolved once its conflict markers are gone. Any other conflict, such as a binary file or a file one branch deleted, is resolved once you `git add` or `git rm` the path.
- **On a pass:** it concludes the merge with the message git wrote, or with `--message` when you give one, adds no trailers but `Ktesio-Warn`, and counts no attempt.
- **What the commit holds:** what git merged plus every tracked change made since, and new records under `.ktesio/`. Other untracked files stay out.
- **Review:** the review lenses cover only the files that differ from both branches: the conflicts you resolved and the files both changed.
- **Fast-forward:** if git fast-forwards, there is no merge to conclude.

Give verify free text or a done task. A task that isn't done is refused until the merge is concluded or dropped with `git merge --abort`.

### Rebases, cherry-picks and stash pops

Only a merge is concluded by verify. A rebase, cherry-pick or `git am` that stopped has a commit of its own to make, under its own message and author, so verify makes none inside it. It answers `pause`, runs nothing and counts no attempt:

- **With a path still unmerged**, with or without `--commit`. `failure` names the operation and the paths. A conflict a `git stash pop` left is refused the same way. `git add` or `git rm` settles a path.
- **With every conflict added**, for `--commit` only. `ktb verify` without it checks the resolved tree.

A revert keeps no author, so it is refused only while a path is unmerged or, of several commits, while some are still to be reverted. Otherwise verify commits it like any change, also one that `git revert --no-commit` left open.

Go on with the command `failure` names first. For a planned task over a cherry-pick that is `git cherry-pick --quit`: it ends the operation and keeps the changes, and the next verify commits them as the task's. `--continue` makes a commit that is not the task's, so the task would have no work left to verify. When several commits were being picked, `--quit` also drops the ones not picked yet: `failure` names them and the command that picks them after the task's commit. With `git cherry-pick --no-commit` of several, where one commit is to hold them all, that command comes before it. A rebase or `git am` has no such way out: finish it with `--continue`, and make the task's change after it. A rebase stopped between commits, by `edit`, `break` or a failed `exec`, takes verify's commits as usual, also over a revert or cherry-pick you make there.

## When a check fails

`failure` holds the failed command and its output. Output over 40 lines is cut to the lines that say what failed:

1. test-runner, compiler and linter failure lines, with the two lines after each;
2. other lines that mention an error;
3. the last three lines.

Lines that report a pass are never kept. The output is saved to `.ktesio/cache/logs/<task>.log`, and `failure` ends with that path. The file is replaced by the task's next failure and removed after a week.

verify keeps at most the first 1 MiB and the last 4 MiB of a check's output, cut at line ends. A line `[ktb: N bytes of output left out]` marks the gap. So the output ktb holds stays near 6 MiB however much a check prints.

`next` then says what to do: `retry` on the same tier, then `escalate` one tier, then `stop` for that branch only. [Escalation](@/docs/routing.md#escalation) covers the steps.

A check still running at the timeout is stopped rather than failed by its own output: its `ran` entry has `timeout: true`, and `failure` opens with `timed out` and the seconds. It still counts as an attempt. On a busy machine, verify again with `--timeout SECONDS` or `KTESIO_VERIFY_TIMEOUT_S` set. Neither is written to the repo.

Some checks fail for a reason no attempt can fix. They answer `stop` at once, with the reason:

- a tool that isn't installed (`command not found`, `No module named pytest`);
- a command that needs a clean tree. Checks run before the commit, so `cargo package` needs `--allow-dirty`;
- the machine, not the code: a full disk (`No space left on device`), an I/O error, or a process the system killed. Its `ran` entry has `infra: true`, and the reason says what to free.

A failed check names the tests its output lists as failing (cargo, go and pytest lines), in its `ran` entry's `failed` and in `failure`. Each `ran` entry says `why` it ran.

### A repo-wide check fails after the task's check passed

For a stopped task, follow [verification recovery](@/docs/verification-recovery.md#when-an-attempt-stops). In a controlled workflow only the approved runner can verify and commit. The following fallback applies to unmanaged workflows that permit it and have retries left.

Verify still holds the commit: the repo's commands are part of what done means. With `--commit`, when a repo-wide command fails after the task's own check passed, or fails on the machine, `failure` ends with how to go on:

- verify again: checks that passed are cached, so only the failed command and the ones after it run;
- or, as a last resort when it failed on the machine or on tests the change doesn't touch, commit the work yourself: stage the task's changes (not `left_out`) and run `git commit -F -` with the message `failure` gives, trailers included.

A failing task check, control or coverage floor gets no such path. A commit made this way leaves the task's verify outcome as it was.

### A test red by design

Some tests fail until a step outside the repo happens, such as a build guard that passes once a key is set at deploy time. Verify has no per-run excuse for a failing command. Record the failure instead:

1. Leave that test out of the lane in `[verify] commands`: use the runner's exclude option, or a script that runs the lane without it.
2. Record a `control` that runs it, with severity `warn`, and say in its body what it waits for: `ktb record control --title "Build guard waits for the site key" --check "npm run test:guard" --severity warn < body`.
3. While it fails, it doesn't block the commit: verify lists it in `flags` and names it in the commit, a merge's too, as `Ktesio-Warn: <control id>`. Every verify runs it again. Controls run only once the repo's commands pass, so a commit made by hand after a failed lane has no `Ktesio-Warn`.
4. Once the step is done, supersede the control with one of severity `error`.

### Chained lanes

A test script that chains its suites with `&&` stops at the first failure, and verify sees only that one. List the lanes as separate `[verify] commands` entries instead, each with the [paths](#what-a-command-s-paths-leave-out) it covers when a lane is slow. Verify still stops at the first lane that fails, but `ran` names it, and the lanes that passed are cached on the next run.

## Review lenses

Every verify reply carries `review`: the `lenses` to review the change through, and `when` to do it.

| Lens | Raised when |
| --- | --- |
| `correctness` | always |
| `adversarial` | always |
| `consistency` | always |
| `security` | the task carries a risk tag, a dependency manifest changed (`Cargo.toml`, `package.json`, `go.mod`, `pyproject.toml` and the like), or a changed file's path names auth, login, token, crypto, secret, password, session or permission |
| `ux` and `copy` | a UI file changed outside its comments |
| `performance` | the task carries the tag `hot` |

The risk tags that raise `security` are `security`, `auth`, `money`, `payment`, `migration`, `public-api` and `schema`.

A task carries the tags of the files it changed and of the files it names. A follow-up on a done task that changes only records and prose (`.md`, `.markdown`, `.rst`, `.adoc`) carries only the tags of what it changed, as a `docs` task over those files does, so a docs fix after a risky task is reviewed with the slice.

A UI file is UI code, a stylesheet, markup or a copy catalogue. A UI file that equals its committed version once comments, trailing spaces and blank lines are dropped doesn't count. When verify can't tell, it raises `ux` and `copy`. The flag asks you to check the copy against the intent and summarizes up to five paths.

In the CLI JSON and MCP reply, `review.copy_triggers` lists the relative path and reason for each file that prompted review. A callback change in a browser fixture and a label edit in a component can appear together.

```json
{
  "copy_triggers": [
    {"path": "tests/Browser.tsx", "reason": "file_extension"},
    {"path": "src/Button.tsx", "reason": "jsx_text"}
  ]
}
```

- `file_extension` means the file type warrants a look. A callback, style or dynamic label can affect what users see.
- `catalog_path` means the path matches the `locales/` or `i18n/` rule.
- `jsx_text` means literal text between JSX tags changed compared with HEAD. This checks syntax in `.jsx` and `.tsx`, without running the component. It cannot establish what appeared on screen.

Tests, fixtures and email templates follow the same rules as other files. If either version is missing, unparseable or larger than 256 KiB, the JSX comparison falls back to the path rule. The list omits source text and is absent when no file triggers review.

`when` says at which point to review:

| `when` | Meaning |
| --- | --- |
| `task` | the task carries one of those risk tags. Review it before moving on |
| `slice` | review with the slice diff, once its tasks are done |

### The slice's lenses from any checkout

Slices and tasks live in one checkout's run state, but every task commit carries `Ktesio-Slice`, `Ktesio-Task` and `Ktesio-Review`. So `ktb status` (MCP `status`) in any checkout of the branch, another worktree or a clone, gives `review`:

```json
"review": {
  "slice": "slc-4k2m9p",
  "intent": "int-0ke8et",
  "tasks": ["tsk-8d2kqa", "tsk-q3m7vw"],
  "lenses": ["correctness", "adversarial", "ux", "copy", "consistency"]
}
```

It is the newest slice on the commits HEAD has that none of `origin/HEAD`, `origin/main`, `origin/master`, `main` and `master` has, `tasks` holds at most its 100 newest task ids, and `lenses` is every lens its commits name, in the table's order. It reads the `Ktesio-*` lines of each message's last paragraph itself, so a tracker line such as `Refs ABC-12` there doesn't hide them. On `main` or `master`, in a repo with none of those five refs (a default branch by another name and no `origin/HEAD`), or in a repo with no intents, there is no `review`: use the lenses of the last verify. `ktb run <slice>` in a checkout without that slice's run state names the same tasks and lenses.

The `ktb-build` skill runs the review: one `ktb-review` agent per lens, each with a fresh context, the diff and its lens, for at most 2 rounds. Codex reviews inline, one lens at a time. Commit the fixes with `verify` on the slice's last task. They go in as follow-up commits and don't count as attempts. This works in any worktree or clone of the branch: where the slice wasn't planned, `verify` takes a task that a commit on the branch names, and scopes the fix to the files the slice's commits changed. It writes only that checkout's run state.

## Reject and revert

`ktb reject ASM` settles an assumption that turned out wrong. It writes a "Rejected:" decision that supersedes the assumption, with no `paths`, and lists the commits built on it. The decision opens with `Rejected <id>: "<title>" does not hold.`, then `--note T` as `Instead: T`, then the assumption's text quoted under "What it assumed, now ruled out", so nobody reads it as holding.

```sh
ktb reject asm-… --note "fees are charged to the receiver" --revert
```

With `--revert`, it also undoes the code:

1. It refuses when the working tree has uncommitted changes to tracked files, or while a revert, cherry-pick, merge or rebase is in progress. Commit or stash the changes first, or finish or abort that operation.
2. It reverts every commit with a `Ktesio-Assumption: <id>` trailer line for exactly that id (however many spaces follow the colon), newest first, without committing. `digest` counts the same commits for each assumption it lists.
3. It restores `.ktesio/` to exactly `HEAD`, so every record survives, and stages the rejected decision. No other untracked file under `.ktesio/` is committed.
4. It makes one commit, `Revert work built on rejected assumption <id>`, with `Ktesio-Rejected`, `Ktesio-Decision` and `Ktesio-Reverted` (the short shas it undid) trailers, so `plan --close` stops listing commits the reject already reverted.

The records stay so the memory of what was tried, and why it was rejected, survives the rollback.

It refuses before writing anything when a commit is a merge (revert it by hand with `-m`) or touches an ignored local file the revert would overwrite. If the revert hits a conflict, a hook refuses the commit or the commit outlasts `[verify] commit_timeout_s`, `reject` aborts it, puts tracked files back as they were (edits made meanwhile are kept; if git refuses to reset, the error says the tree may hold part of the revert) and says so, with git's first line. The decision is already written, stays on disk as an untracked file, and the error gives the `git revert` command to run by hand.

Without `--revert`, nothing in the code changes. Either way, the tokens spent on those commits count as rolled back in `digest`. You can list them yourself (this also finds a message that names the id outside a trailer):

```sh
git log --grep "Ktesio-Assumption: asm-…"
```

`ktb accept` and the rest of settling are in [Status, digest and settling](@/docs/status.md#accept-or-reject-an-assumption).

## Lost replies

Use [verification receipts](@/docs/verification-recovery.md) before starting a second attempt.
