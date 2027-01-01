---
title: "Headless and goal runs"
description: "How ktb run drives a planned slice or a whole goal with nobody at the keyboard, and what to do when a run reaches its cap."
weight: 40
extra:
  group: "guides"
---

Once a project chooses a tracker or none, use [controlled execution](@/docs/workflow.md). Direct headless runs remain available for previews and existing projects without this setup.

`ktb run` builds without a person in the session. Use `ktb run SLICE` to finish a planned slice headless, and `ktb run --intent GOAL` to build every unfinished intent under a goal. Read this page before you leave a run unattended.

```sh
ktb run slc-…                            # a planned slice
ktb run --intent int-… --max-usd 20      # a whole goal, with a spend cap
```

## Run a slice

`ktb run SLICE` drives a planned slice with no model chosen by hand. It also takes a task id, to run that one task, or nothing, to run the newest open slice. By default, it runs tasks one at a time in group order. For each task, it does the following:

1. It builds the prompt from the task and its context pack. This happens in code, with no model call.
2. It runs the task on its tier through the host's CLI.
3. It reads back the token use and, where the host reports it, the cost.
4. It calls `verify` with `--commit`.

For a task explicitly marked as risky, submit its [triage verdict](@/docs/routing.md) before running or verifying it. You can still preview the run and request a context pack.

The prompt tells the session that only the task's `files` are committed, and to `git add` any other file it needs. What verify left out is in the task's `left_out`. See [What a commit holds](@/docs/verification.md#what-a-commit-holds).

`ktb run SLICE --dry-run` shows the tier, model, effort and command for each planned task. It starts no agents and records no attempts, outcomes or spend. Repeated previews leave tasks, the slice, Git HEAD and your working tree unchanged.

Suppose B depends on A and C depends on B. After A stops, the preview shows A as `stopped` with [recovery instructions](@/docs/verification-recovery.md#when-an-attempt-stops) and B and C as `skipped`. Asking for B or C by id while A is stopped also skips it.

`ktb run SLICE` resumes the slice, passing over completed tasks. If A succeeds on retry, the same run starts B, then C once B succeeds. If A stops again or pauses, B and C stay blocked.

`--host H` picks the host, in place of `[run] host` or the host in use. With no `--host`, no `[run] host` and no host session, the run uses the first host, alphabetically, among the hosts under `[tiers]` in `ktesio.toml` that can run headless, else the first of them. A repo with opencode and zcode tiers therefore runs on opencode. Set `[run] host` to choose another.

Use `ktb run SLICE --parallel` or set `parallel = true` under `[run]` to run independent tasks in the same group at once. Start with a commit and a clean tracked tree. If tracked files have pending changes or fewer than two tasks are ready, the group runs sequentially.

With `ktb workflow focus INTENT`, the group runs one task at a time even with `--parallel`. Each worker and retry checks the shared outcome before launch. If the task pauses, inspect `ktb workflow progress TASK` and [review the next action](@/docs/workflow.md#review-a-paused-action). An approved worker can finish its verification. A retry needs a fresh check.

Each parallel task gets its own Git worktree under `.ktesio/cache/worktrees/`. Ktesio Build applies passing commits to your checkout in task order and removes the temporary worktrees when the group finishes. To run checks within one task concurrently, see [Verification](@/docs/verification.md#how-commands-run).

One `ktb run` runs per checkout. It holds an operating-system lock on `.ktesio/cache/run.lock` while it runs, so a second one in the same checkout exits at once with code 3 and names the pid of the run that holds it. The system lets go of the lock when that `ktb` exits, even when it crashes or is killed, so there is never a lock to remove by hand. A goal run takes no run lock itself: the `ktb run` its session starts does. `--dry-run` starts nothing and takes none. To run two slices side by side, use two worktrees.

## How each host is driven

| Host | Command |
| --- | --- |
| Claude Code | `claude -p --model M --effort E --output-format stream-json` |
| Codex | `codex exec --json -m M -c model_reasoning_effort=E`, or `codex exec --json --profile ktb-<tier>` when the profile matches |
| GitHub Copilot CLI | `copilot -p --model M --effort E` |
| ZCode | `zcode -p --json`. It has no model flag, so it runs its own model |
| OpenCode | `opencode run --standalone --archived --format json --auto`, with `--model provider/model#effort` when the tier sets a model |
| Gemini CLI | `gemini -p ... --output-format stream-json --approval-mode yolo`, with `--model M` when the tier sets a model |
| Aider | `aider --message ... --yes-always --no-auto-commits --no-stream`, with `--model M` when the tier sets a model |
| Cursor, Antigravity, Windsurf, Cline / Roo Code, or anything else | the command in `[run] cmd` |

`M` and `E` are the tier's model and effort from `[tiers.<host>]`. A model of `default` passes no model flag. On OpenCode the effort is the `#effort` suffix of the model.

For Codex, `ktb run` reads `ktb-<tier>.config.toml` in `$CODEX_HOME` (normally `~/.codex`). It uses the profile only if its model and reasoning effort match this repo's tier. For `default`, the profile must omit `model`. Runs leave profiles unchanged.

A relative `CODEX_HOME` resolves from the directory where you invoke `ktb`. If you run `CODEX_HOME=profiles ktb run --host codex` from `repo/sub`, Codex uses `repo/sub/profiles` for profiles and session logs even though it starts in `repo`.

A custom `[run] cmd` runs through `sh -c` with the prompt on stdin and `KTESIO_TIER`, `KTESIO_MODEL`, `KTESIO_EFFORT` and `KTESIO_TASK` set. It reports usage with a stdout line `ktesio-usage: TOKENS [USD]`.

Claude Code and Codex get the prompt on stdin, while Copilot, ZCode, OpenCode, Gemini CLI and Aider get it as an argument. A prompt over 96 KiB (16 KiB on Windows) is too long for that on some systems, so Copilot and OpenCode then get it on stdin too, and ZCode, Gemini CLI and Aider read it from `.ktesio/cache/prompt-<pid>.md`, which is removed when the call ends.

The variables `KTESIO_CLAUDE_BIN`, `KTESIO_CODEX_BIN`, `KTESIO_COPILOT_BIN`, `KTESIO_OPENCODE_BIN`, `KTESIO_GEMINI_BIN` and `KTESIO_AIDER_BIN` name the host binary to start. All `[run]` keys are in [Configuration](@/docs/configuration.md).

## When an attempt goes wrong

| What happens | What `ktb run` does |
| --- | --- |
| verify fails | it retries once on the same tier, with the failure in the prompt. Then it escalates one tier. Then it stops that branch only |
| a check no attempt can fix: a missing tool, or one that needs a clean tree | it stops that branch at once and says why |
| the attempt is stuck: it changes no file for `[run] stall_s` seconds, or passes `[run] timeout_s` | the attempt is stopped and the task escalates straight away. Its tokens still count. On Windows the host is ended with its whole process tree (`taskkill /T /F`) |
| the host finishes but never exits | the process is ended, and its result still counts |
| the host fails: it can't start, it exits without success having printed no output tokens and changed no file, or it reports an error from its model API (an outage, a rate limit, a spent quota), also part way through its work or in a result it lingers after. `ktb` reads that error from Claude Code, Codex, Copilot and OpenCode | the attempt isn't verified and records no outcome, so the tier's record is untouched. There is no retry, escalation or backoff: the whole run stops, the task keeps its state (planned, or failed after an earlier failed attempt), and the reply is printed with `stopped` set to `host unavailable: <error>`. Its tokens still count, any work it did stays in the tree, the slice stays open, and `ktb` exits 1. Run `ktb run` again once the host is back |
| the host's CLI does not know a flag ktb passes, or its value (it is older or newer than this `ktb` expects) | as when the host fails, but `stopped` is `host refused: <what it said>`. Trying again fails the same way, so `ktb status` names `ktb doctor`, which shows the CLI's version, until the next run in the checkout. A custom `[run] cmd` is not read this way |
| the host exits but leaves processes behind (a shell it moved to the background) | on Unix each host runs in its own process group, and what is left in it is killed as the host exits. A process that left the group keeps running, but `ktb` waits at most 5 s more for the output it still holds |
| you press Ctrl-C, or `ktb` gets SIGTERM or SIGHUP | the agent's process group gets SIGTERM, then SIGKILL if any of it is still there after 10 s, and nothing new starts. The attempt isn't verified and records no outcome; its work stays in the tree. A check that was running is killed with its group. Spend is settled. Ctrl-C and SIGTERM mark the slice `stopped` (after a re-plan, only if it is still open), and `ktb status` [names it](@/docs/status.md#a-stopped-slice) with the command that goes on with it. SIGHUP, from a closed terminal or a lost connection, leaves the slice open: run `ktb run` again. The reply is printed with `interrupted` naming the signal, and `ktb` exits 128 plus the signal (130 for Ctrl-C) |
| `ktb` itself is killed (`kill -9`, a crash, a machine out of memory) | the agent, check or commit it had started works on, in its own process group. The next `ktb run` in the checkout, of a slice or a goal, ends it before it starts an agent of its own (SIGTERM, then SIGKILL after 2 s), and says so on stderr; what it changed stays in the tree. A run lists what it starts in `.ktesio/cache/run.pids` as process id and start time, so a process that only got the same id since is never touched. A commit made from a terminal shares `ktb`'s process group and is not listed |
| the goal run that started this `ktb run` is killed or has ended | nothing more starts, and an attempt that was running is not verified or committed: its task is `interrupted`, its work stays in the tree, `stopped` names the goal run and the slice stays open. A session left behind that calls `ktb run` is refused the same way. The next `ktb run` outside that session ends it |
| a re-plan changes the slice while the run goes on (`ktb plan` on the same slice, or `--close`) | a dropped task is `removed`. One that hasn't started never starts. A running attempt skips verification and records no outcome. After saving any work as `ktb: removed <task>`, the run continues with the tasks it read at the start. Tasks the re-plan added wait for the next run. The run passes only when the slice still has tasks and every one is done (`ktb run <task>` passes only when its task is done). It changes the slice status only while the slice is open, so a closed slice stays closed and one with added tasks stays open |
| a rebase, cherry-pick, merge or stash pop is unfinished in the checkout, before an agent starts or because one left it | no task can be committed there, so the run ends and no other agent starts. The task is `paused`, `stopped` names the operation and the command to go on with, and the slice stays open: run `ktb run` again once it is finished. One that was there before the agent is nobody's task: finish it with its own `--continue`, or drop it. So is a revert not committed yet, when it changes files the next task does not name |
| git can't say what is in the checkout before an agent starts (another user's, an inherited `GIT_DIR` of another repo) | the same: the task is `paused`, `stopped` says `no agent was started:` and git's error with its fix, and the slice stays open |
| the task waits on an assumption whose leash is spent | the task is paused before anything runs |
| the checks pass, but the commit would leave out changes they ran with or that cite its checks | the task is paused with its work in the tree and the changes named in its `failure`. Stage the task's own or commit by hand, then run again |

When a task stops, `ktb run` skips its dependents and saves its edits as `ktb: stopped <task>`. Independent tasks can continue once Git confirms the save and the tree is clean. The check includes untracked files and excludes `.ktesio`. A clean tree needs no stash. A confirmed save puts the stash commit's SHA in the task's `stash` field. Use `git stash apply <sha>` to restore it even after later saves move `stash@{0}`.

If Git can't confirm the save or the clean tree, the whole run stops, even if a re-plan removed the task. The reply's `stopped` names the task and explains what failed. The edits may be in the tree, in a stash or in both. Check `git status` and `git stash list`. Inspect any candidate with `git stash show -p -u <sha>` and secure the edits before you resume. An older stash can have the same message.

Each task in the reply has a `status`:

| Status | Meaning |
| --- | --- |
| `done` | verified and committed |
| `stopped` | out of attempts, or a check no attempt can fix. `stash` names a confirmed save |
| `paused` | an assumption must be settled first, a stopped rebase, cherry-pick or the like finished first (that ends the run), or its commit is held over changes it would leave out |
| `skipped` | a task it depends on stopped or paused |
| `capped` | a goal run's cap was reached before it started |
| `interrupted` | Ctrl-C, SIGTERM or SIGHUP stopped it, or the goal run it belongs to ended. Its work is in the tree |
| `unavailable` | the host failed. The attempt recorded no outcome, the slice stays open and the run stopped |
| `removed` | a re-plan dropped it while the run went on. `stash` names a confirmed save |
| `error` | verify itself failed, for example git or the state store. Its work is in the tree, the run stopped, and `stopped` says `verify failed: <error>` |
| `planned` | a dry run |

[Escalation](@/docs/routing.md#escalation) explains the retry and tier steps.

## Safety rules for headless sessions

A headless session may not change the machine outside the repo.

- **Claude Code** runs with a `--disallowedTools` rule, and **Copilot** with a `--deny-tool` rule, for each of these: `sudo`, system package managers (`brew`, `port`, `apt`, `dnf`, `yum`, `pacman`, `snap`), global `npm`, `pnpm`, `yarn`, `pip`, `pipx`, `uv tool`, `cargo`, `go` and `gem` installs, and `rustup`, `mise` or `asdf` global changes.
- **Codex** runs in its `workspace-write` sandbox.
- **OpenCode** gets the same denied commands as a bash deny rule, in the `OPENCODE_CONFIG_CONTENT` of each run. Its own config and the repo's `.opencode/` stay as they are.
- **Every host** gets a prompt rule: stop and name a missing tool instead of installing it. ZCode, Gemini CLI, Aider and a custom `[run] cmd` get only this rule.

The prompt also tells the session not to commit and not to touch `.ktesio/`. `verify` makes the commit.

> [!WARNING]
> The deny rules exist because a prompt rule alone was not enough: a goal session once ran `brew install` on the machine it ran on. Gemini CLI uses `--approval-mode yolo` and Aider uses `--yes-always`. Use a trusted checkout and isolate the environment if the host must stay inside the repo.

## Run a goal

`ktb run --intent GOAL --max-usd N` (or `--max-tokens N`) builds a goal unattended. A goal is an intent whose `depends_on` links name its parts. A single intent works too.

The run works through every unfinished intent under the goal, in the order `status` would pick them. Each intent gets one fresh headless host session on `[run] goal_tier` (`balanced` by default), so context never piles up across intents. That session follows the unattended path of `ktb-build`:

1. `ktb pack`;
2. `ktb plan`, leaving unresolved choices open and stopping affected tasks;
3. `ktb run <slice>`, which runs, verifies and commits each task.

Progress is worked out again from records and git after each session. Running the same command again resumes at the first unfinished intent.

A goal run will not start without a cap, from `--max-usd`, `--max-tokens`, or `[run] max_usd` / `max_tokens`. [Spend caps](@/docs/budgets.md#spend-caps) says how spend is counted, across reruns and crashes.

`--dry-run` lists the unfinished intents in the order they would run, assuming each one finishes, and starts nothing.

### When a goal run stops

Before each goal session, Ktesio Build checks for a [focused outcome that needs review](@/docs/workflow.md#review-a-paused-action). A hold stops the run before the session starts.

The run stops on its own:

- when the goal is done;
- when every intent left is unfinished after its session, or waits on one that is. An unfinished intent is passed over, so intents that don't depend on it still get their session. The reason lists each one with the last line of its session's reply;
- when the host failed in a session, as in [When an attempt goes wrong](#when-an-attempt-goes-wrong): an error from its model API (a rate limit, a spent quota), or an exit with no output, no change and no commit. No other intent gets a session, and `stopped` is `host unavailable: <error>`. Run the same command again once the host is back;
- when every intent left is on hold;
- when the cap is reached. Nothing new starts once the metered spend reaches it. A session that reaches it while running is asked about first, as described below;
- when a call reports no usage at all, or no cost while the only cap is in USD, since the cap can't be enforced after that. Codex reports tokens only, so use `--max-tokens` there;
- after twice as many sessions as there were unfinished intents at the start;
- on Ctrl-C, SIGTERM or SIGHUP. The session's process group gets SIGTERM and up to 15 s to end, so its nested run stops its agent and settles as above, then SIGKILL; any agent still listed is killed, open spend rows are closed and the run is marked stopped, with no question left open. `stopped` starts with `interrupted by SIGINT` (or the signal that came), the session's work stays in the tree, and `ktb` exits 128 plus the signal.

One session may take `[run] session_s` seconds, its nested runs included. A session killed at that limit also ends the agents its nested run started.

## At the cap

The run checks each session every 2 seconds, counting the usage it has reported so far. When the cap is reached mid-session, the session keeps running and the run asks what to do, on stderr and in `ktb status` (its `next`). Its nested run starts no new attempt until there is an answer. If the goal run's `ktb` dies with the question open, the nested run stops waiting and leaves its task `capped`.

Answer with `ktb run --answer WORD [RUN]` from any shell, or type the word in the terminal that runs the goal. Without `RUN`, the answer goes to the newest goal run that is waiting.

| Answer | What it does |
| --- | --- |
| `keep` | lets the session run past the cap. Its nested attempts continue. No new session starts after it |
| `pause` | stops the session's processes so you can inspect the tree. Paused time doesn't count towards `session_s` or `timeout_s` |
| `kill` | ends the session. Its commits stay, and its uncommitted work is stashed as `ktb: stopped <intent> at the cap` |

A paused session waits for a second answer:

| Answer | What it does |
| --- | --- |
| `continue` | resumes it past the cap, as `keep` does |
| `redo` | ends it, stashes its uncommitted work and starts the intent over, past the cap |
| `kill` | ends it, as above |

With no answer within `[run] cap_wait_s` (30 minutes by default), the session is paused.

After a `kill`, the reply's `stopped` says how many commits the session made and gives the `git revert` command that undoes them, so you can decide what to keep.

If Git can't confirm the save or the clean tree after `kill` or `redo`, the goal stops. No new session starts and `redo` grants no permission to exceed the cap. Follow the [recovery steps above](#when-an-attempt-goes-wrong) before running again.

Pausing uses `SIGSTOP`, so it needs a Unix system. Elsewhere `pause` kills the session.

## The reply

A goal run's reply has:

| Field | Holds |
| --- | --- |
| `pass` | true when the goal is done |
| `stopped` | why it ended early |
| `steps` | one per session: `intent`, `done`, `tokens`, `usd`, `ms` and `reply` |
| `stashes` | confirmed saves from this run's tasks and sessions, each as `<sha> ktb: stopped ...` or `<sha> ktb: removed ...`. `git stash apply <sha>` restores one |
| `cap` and `spent` | the cap, and the spend across the goal's counted runs. See [Spend caps](@/docs/budgets.md#spend-caps) |
| `order` | on a dry run: the unfinished intents in build order |

`ktb run` exits 1 when the slice or the goal is not done, and 128 plus the signal when Ctrl-C, SIGTERM or SIGHUP stopped it.
