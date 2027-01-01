# Changelog

All notable changes to Ktesio Build. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow [Semantic Versioning](https://semver.org/). Each version's section becomes the notes of its GitHub release.

## [0.0.44] - 2027-01-01

**Upgrading from 0.0.43** — Run `ktb update` or change the mise pin to `0.0.44` and run `mise install`. Review `ktb init --dry-run`, run `ktb init` and `ktb sync`, then restart your agent sessions. Inspect a fresh snapshot before reissuing any operator approvals. For work in progress, select the original acceptance intent and record the latest proof. Earlier activity needs explicit evidence. (#452)

### Keep the original outcome in view

- Select one parent per clone with `ktb workflow focus INTENT`. Linked worktrees and new supporting tasks retain the clock, evidence and decision history. Resume with `ktb workflow focus` and check `ktb workflow progress TASK` before spending. (#452)
- Verification through the CLI or MCP and controlled actions record evidence automatically. Use `ktb workflow observe` for external attempts, merges and proof. A successful supporting commit and its merge count once. Missing observations show as `unmeasured`. (#452)
- With a focus, two misses, two prerequisites or 90 minutes without advancing proof pause new verification, worker launches, retries and goal sessions. Focused batches run in order. A direct checkout with an approved exception can record the owner's decision with `ktb workflow review` for one action within 15 minutes. Controlled execution still requires the operator. Approved recovery stays available. (#452)

### Estimate model use

- Focused headless runs collect reported model usage. For direct work, submit measured counts with `ktb workflow usage TASK` or import usage from a dedicated Codex thread with `ktb workflow usage TASK codex`. Inspect the provider, model, rates and source. Reprice with `ktb workflow prices TASK`. (#452)
- Price lookups fetch public tables for the reported provider and model over HTTPS with curl and reuse rates for an hour. Usage stays local. Set `KTESIO_NO_PRICE_FETCH=1` to disable these lookups. Missing counts or rates stay unknown. Standard API estimates cannot replace reconciled charges or authorize spending. (#452)

### Regression coverage

- The offline replay starts without evidence and checks five linked worktrees, two failed attempts, a reviewed diagnostic, two supporting merges and an approved rollback. See the [development guide](https://build.ktesio.dev/docs/development/#replay-linked-worktrees). (#452)

## [0.0.43] - 2026-12-31

**Upgrading from 0.0.42** — Run `ktb update` or update your mise pin to `0.0.43` and run `mise install`. Review `ktb init --dry-run`, run `ktb init` and `ktb sync`, then restart agent sessions. Refresh operator policy and reissue approvals from fresh inspection snapshots before controlled work. (#450)

### Progress and deployment

- Use `ktb workflow progress TASK` to see the last proof, time without progress, review triggers, verification estimates and reported costs. Controlled dispatch requires review after 90 minutes, two missed attempts or two prerequisites by default. Operators provide outcome evidence and reconcile metered actions.
- Use `ktb workflow readiness TASK ACTION TARGET` to inspect live approvals. Deployment and pipeline-backed merges and publications now require evidence of the revision, environment, independent review, diagnostic plan and cleanup budget. The runner must check those facts.

### Verification and recovery

- Inspect up to 20 local receipts with `ktb workflow attempts TASK`. Failure types and reused checks help diagnose retries. Keep the current stop and request a bounded repair when necessary.
- Cached passes now depend on environment and Ktesio Build version. Use `KTESIO_RECHECK_ALL=1` or `[verify] full = true` to run all repository lanes on a code change without cache reuse.
- Compare stalled workflows offline with `scripts/bench-workflow.py`. Synthetic runs test the review thresholds. They do not measure production savings.
- The workspace release build optimizes bundled SQLite for size to stay within the Linux binary limit.

## [0.0.42] - 2026-12-31

**Upgrading from 0.0.41** — Run `ktb update`, or update your mise pin to `0.0.42` and run `mise install`. Run `ktb init`, review the generated changes, run `ktb sync` and restart agent sessions.

### Verification

- Missing acceptance references now fail after the assigned task check and before repository commands. The final reference check still runs after controls. (#444)
- Inspect a stopped attempt with `ktb verify TASK --status`. Receipts identify the blocking check when available. Previews preserve the stop. Ask for a bounded repair on the same task and a new verification approval. (#447)

### Planning and workflow

- Amending task files updates untouched generated assumption drafts across dependent tasks. Used, published or manually edited records keep their history. Check `warn` for reconciliation guidance. (#448)
- `ktb workflow inspect TASK` lists changed links and their targets. Execution stays blocked until the operator reconciles the changes. (#445)
- Inspection identifies applicable global, intent and path questions and explains why each one blocks the task. Unrelated paths no longer block independent work. (#446)

## [0.0.41] - 2026-12-26

**Upgrading from 0.0.40** — Run `ktb update`. With mise, change the pin to `0.0.41` and run `mise install` instead. In each project, run `ktb init`, review the refreshed files, then run `ktb sync` and restart agent sessions. Check the installation with `ktb doctor --json`.

### Planning and recovery

- The new `ktb-workflow` skill guides new projects, existing codebases, pivots, performance work and UI, UX or copy tasks. Planning groups related questions, keeps partial answers across restarts and pauses dependent tasks until the user decides. (#438)
- If verification times out, run `ktb verify TASK --status` or pass `status: true` to the MCP verify tool. Check the recorded outcome and commit before retrying. An interrupted attempt requires reconciliation. (#438)

### Work items and execution

- Choose GitHub Issues, Linear, Fibery, Azure DevOps or no external tracker. `ktb tracker guide` explains the selected provider. Queued updates survive restarts and require readback before they count as synced. (#438)
- Set up a [controlled runner](https://build.ktesio.dev/docs/workflow/) before saving a tracker choice, including `none`. That choice enables controlled execution. The runner checks the task, revision, budget and approval before acting. A merge that deploys needs approval for the target environment. (#438)

### Release checks

- Upgrade checks can now fetch GitHub attestations for older binaries that shipped without a bundled provenance file. (#434)

## [0.0.40] - 2026-12-26

**Upgrading from 0.0.39** — Run `ktb update`. With mise, change the pin to `0.0.40` and run `mise install` instead. In each repo, run `ktb init`, review and commit the refreshed files, then run `ktb sync`. The new index stores imports and keeps your run history. Restart agent sessions so their MCP servers can read the new index. Check the setup with `ktb doctor --json`.

### Hosts and teams

- `ktb init` now supports Cursor, Gemini CLI, Antigravity, Windsurf, Cline / Roo Code and Aider. Gemini CLI and Aider can run headless tasks directly. For the editors, set a custom `[run] cmd`. (#429)
- `ktb ui` shows work by status, decision history, assumptions, drift and costs. Use `ktb ui --html --file report.html` for a standalone report. Teams can read shared decisions, contracts and lessons from local folders with `[memory] shared` and opt into sharing routing outcomes with `[team] auto_share`. (#430)

### Running and checking changes

- `ktb run --parallel` runs independent tasks in separate Git worktrees and brings passing commits back in task order. In `[verify]`, enable `parallel` for independent commands or `graph` to include checks for code that depends on a changed file. (#426)
- Preview stale record references with `ktb check --fix-citations --dry-run`. Both `check` and `digest` can write Markdown, and the new GitHub Action posts check results. Use `ktb tracker pull` or `push` to sync intent status with GitHub Issues. (#427)

### Indexing and search

- The index extracts symbols from 17 more languages and formats, including C++, Swift, SQL and Terraform. It uses resolved imports before matching names when linking files. (#428)
- Search can read the vocabulary and cached vectors directly from memory-mapped files. Older KTE1 models still work. Looking up one record by ID and checking project status do less work on a warm cache. (#424)
- Common commands read Git metadata and the Git index directly to start fewer subprocesses. They fall back to Git for unsupported layouts and environment overrides. (#425)

### Installation and updates

- Starting with this version, binary updates verify signed build provenance for the archive and checksum file before extraction. A missing or invalid proof stops the update. The verifier runs without GitHub CLI. (#423)
- `ktb update --refresh-roots` refreshes trusted Sigstore roots using signed metadata. The binary install scripts verify provenance when `gh` is available. Set `KTB_REQUIRE_PROVENANCE=1` to require it. Windows CI now runs workspace library and binary unit tests. (#431)

## [0.0.39] - 2026-12-23

**Upgrading from 0.0.38** — Run `ktb update`. If you use mise, set the pin to `0.0.39` and run `mise install` instead. Run `ktb init` in each repo, review and commit the refreshed files, then restart your agent sessions. Check each configured host with `ktb doctor --json`.

### Verification

- `ktb verify` explains why it asks for UX and copy review. A callback edit in a TSX fixture can trigger review by file type. A change to literal text between JSX tags gets a separate reason. The terminal shows up to five paths. CLI JSON and MCP list every path and reason in `review.copy_triggers`, including matches on translation catalog paths. (#421)

### Search and records

- The [recall comparison](https://build.ktesio.dev/docs/recall-results/) shows which answers five embedding models found or missed across four releases. The default model and ranking stay the same. (#419)
- The records guide explains how to preserve useful search terms when a rule changes and how to check that a replacement answers the old question under the current policy. (#418)

### Testing

- Retrieval PRs compare the proposed and base binaries on the same records. CI blocks a net loss of first-place or top-five hits. All PRs still run the pinned checks. A trace helps contributors find where an answer lost rank. (#417)
- Recall tests report results for mixed record types and human-reviewed alternatives separately. The original 58 questions and their scoring stay the same. (#416)

## [0.0.38] - 2026-12-20

**Upgrading from 0.0.37** — Update `ktb`. If you use mise, set the pin to `0.0.38` and run `mise install`. Run `ktb init` in each repo and review the refreshed files, including `.ktesio/installed`. Commit the changes, restart your agent sessions and check each configured host with `ktb doctor --json`.

### Planning and progress

- `ktb status --left` shows checks cited only in the working tree and names tasks being verified. On unfinished plans, a staged citation can no longer finish an intent or unblock a parent. Planning and goal runs use the same evidence. (#413)
- `ktb status --left --worktrees` finds citations on sibling worktree branches for checks missing on this page. Unmerged work stays outside this branch’s counts. (#407)
- Set `risk: true` on a planned task to require a separate triage verdict and at least the balanced tier, even on a new path. (#409)

### Checking and recording decisions

- `ktb check --all --review` shows the files shared by stale decisions once. Select IDs with repeated `--confirm` flags, the reviewed `--expect` digest and a shared `--note`. Each selected decision keeps its own confirmation. (#414)
- Drift checks compare commit days and record dates in UTC, including changes near midnight. (#405)
- Record creation identifies accidental trailing whitespace and spaces before indentation tabs before assigning an ID. Existing records stay intact. (#403)

### Diagnostics and context

- Digests skip successful Node summaries such as `ℹ fail 0` when a later test runner reports a failure. (#401)
- npm retries group by the underlying diagnostic and relevant project location when available. The full log remains available. (#404)
- Free-text packs can include files named by multiple matching records while keeping the first two code matches. (#400)
- Independent links can break near ties between the first two hybrid recall results. (#406)

### Testing

- Search comparisons replay historical pull requests on their frozen parent commits. (#399)
- Six multi-file plans check whether packs keep required instructions, signatures and evidence under context pressure. Default limits are unchanged. (#402)
- The comparison report checks all 54 trials for complete pairs, costs, retries, failures and safety regressions. (#408)
- Workflow regression tests share an executable and keep isolated Git fixtures. (#410)

## [0.0.37] - 2026-12-19

**Upgrading from 0.0.36** — Update `ktb`. For mise, change the version pin to `0.0.37` and run `mise install`. Run `ktb init` in each repo. Review and commit the refreshed files, including `.ktesio/installed` and any changed `mise.toml`. Restart your agent sessions, then check `ready` for your host in `ktb doctor --json`.

### Verification and agent runs

- An unchanged `check` task needs a successful applicable command or cached pass. If nothing runs or only failed warnings or placeholders remain, amend the task or set `[verify] commands`. (#365)
- `verify` reruns applicable coverage commands. A timeout or nonzero exit blocks the commit. The final percentage must be finite, between 0% and 100% inclusive, and meet the floor. (#367)
- `verify` checks citations after controls finish. Like `status`, it excludes `.ktesio/`, `.agents/`, `.claude/` and `.codex/` at the repo root. `verify --commit` pauses if it would leave out the only evidence for a required check. (#378)
- Citations survive any number of status changes. Rewriting an intent breaks that link, even if a later edit restores the wording. After a rewrite, `pack` refuses old tasks even on a cache hit, and `run` stops before starting the host. Close the old slice and replan. (#391, #366)
- `ktb run SLICE --dry-run` leaves run state and the working tree unchanged. When a stopped task succeeds on retry, its dependents can run in the same invocation. (#371)
- If Git cannot confirm a stash or a clean working tree, `ktb run` stops the entire run. Inspect `git status` and `git stash list` before resuming. Confirmed saves include the stash SHA. (#375)

### Installation and hosts

- `ktb init` and `ktb update --init` preserve permissions, timeouts and other settings when repairing existing MCP entries for Codex, Claude Code, Copilot CLI and ZCode. Incompatible transports or malformed launch fields stop `init` before it writes host configuration. The binary may already have updated. (#369)
- Once you trust a project, a fresh Codex entry automatically approves all Ktesio Build tools, including checks, commits and reverts. The setup guide explains how to restrict them. (#374)
- Codex tier profiles in `$CODEX_HOME` must match the requested model and reasoning effort. For the default model, omit `model` from the profile. Without a matching profile, `plan` selects inline work and `ktb run` passes the settings directly. (#379)
- `ktb doctor --json` reports `ready` for each configured or detected host. Its exit code and `ok` still cover global checks. `ktb update` lists skipped setup paths and reasons in `repo.skips`. (#390)
- The shell and PowerShell installers stop before downloading if the first `ktb` on PATH or the install destination is a shim or mise-managed binary. (#377)

### Context, history and imports

- `pack` counts headings and line breaks, includes each full record once and reserves room for controls covering new files. When the task summary and required controls cannot fit, it reports the minimum token budget. (#381)
- Shorter MCP tool descriptions and build, migration and install guides leave more room in the agent context budget. Tool names and inputs are unchanged. (#370)
- `digest`, `status` and `reject --revert` read evidence from the final commit trailer block. Subjects and prose examples no longer count. The PR template and contributor guide explain how to preserve task trailers through a squash merge. (#388, #382)
- `ktb check` looks for tracked Markdown and assets outside the code index before reporting a missing glob. In a terminal it groups stale warnings by first changed file and keeps every record ID visible. JSON retains individual findings. (#383, #386)
- `ktb import` matches skipped stories by full source path. `--only` limits both skipped and stale reports to the selected paths in previews and imports. (#384)

### Tests and documentation

- Retrieval benchmarks check the requested model on both trees. Missing targets fail the pinned run. The live report identifies and omits unavailable targets. New offline fixtures check task evidence in Rust and Python repositories and exercise three context conditions on six tasks. Pack defaults and retrieval floors are unchanged. (#376, #380, #387)
- An offline test uses GitHub CLI without a login to verify the signed v0.0.36 checksum manifest. Binary installation and updates still check checksums alone. (#368)
- Six verification test targets share an isolated Git fixture. Removed three unused direct dependency declarations from the embedding and storage crates. (#385, #373)
- New review screenshots stay on the pull request. The repository keeps dated links in the review manifest. (#372)
- The historical audit checks past requirements against dated release evidence. The docs explain `commits` and `path_only` in `built_on` replies. Budgets now covers rollback costs, when a revert is refused and how to recover. (#389, #392)

## [0.0.36] - 2026-12-19

**Upgrading from 0.0.35** — Upgrade everyone, including CI, before adding path-scoped `[verify]` commands. Older versions reject the new entries. Run `ktb init` in each repo to refresh skills and agents, then restart MCP sessions.

### Verification and agent runs

- `[verify] commands` accepts entries like `{ run = "npm test", paths = ["web"] }`. Matching uses the whole working tree, including both sides of renames. Plain strings have no path filter. Changes confined to `.ktesio/` still skip repo commands. All commands apply for lockfile changes, root-level files other than docs, changes under `.cargo/` or `.config/`, and empty or uncertain changes. Skipped commands appear in `flags` and never count as passes. (#360)
- `verify` stops if Git can't read the checkout or points at another worktree. Git reads time out after 45 seconds by default. `verify` blocks commits with unresolved conflicts and pauses before committing during an interrupted rebase, cherry-pick or `git am`. Planned commits leave unrelated files staged during checks and exclude new untracked check output. (#357, #356)
- After a crash, the next `ktb run` stops leftover agents and checks it can identify by process ID and start time. Edits stay in the tree. SIGHUP leaves the slice open. Goal runs stop on the first host failure, and `status` points to `ktb doctor` when a host rejects a flag. (#360)

### Indexing and compatibility

- CLI calls reuse unchanged parsed records. New worktrees can start from a vetted sibling’s index and recheck it against local files. Run state stays separate. Large syncs process files in batches within one transaction, and a vector search scores each distinct referenced vector once. (#362)
- MCP read requests can use the previous index while `sync` runs. Requests that need the first index wait for it. When the cache is unwritable, `pack`, `recall --text`, `check` and `digest` flag last-synced results as `stale` or build an in-memory index without run state. Writes still require a writable cache. (#360)
- If Git refuses to list files, `sync` preserves the index and warns. Writes under `.ktesio` refuse links outside the repo. `init` and `doctor` identify Git rules that hide records. (#357, #360)
- An MCP server that detects a newer installed binary or index writer refuses writes until restart. A newer repo stamp alone triggers a warning. After a downgrade, use `ktb sync --full` to rebuild an incompatible index while keeping run state. (#357)
- If the maintainer yanks your version on crates.io, `ktb update` moves binary and Cargo installs to the latest available release, even an older one. When the replacement is older, Homebrew, mise and source installs get manual rollback steps and exit 3. Use `ktb update --init` to replace skills from a withdrawn release. Binary downloads still check `SHA256SUMS`. (#360)

### Releases and dependencies

- Publishing waits for CI to pass on the release commit. Each binary gets a smoke test before upload. Installation and upgrade checks follow publication. Apple Silicon jobs now run on Blacksmith macOS 26, with native Intel install coverage retained. (#356, #363)
- Updated `tree-sitter` to 0.27.3, `rusqlite` to 0.44.0 and CI's `taiki-e/install-action` to 2.91.1. (#358, #359, #361)

## [0.0.35] - 2026-12-13

Speed and resilience under real use: Ctrl-C no longer leaves checks or agents running, a host's leftover background process no longer hangs `ktb run`, and verify, sync and run hold up when another git or another ktb is using git's index or the cache. A sync with nothing to do, `status`, `plan` and verify do far less work, the MCP server runs verify on a worker thread that a client can cancel, and on Windows a check or agent that ktb stops is ended with its whole process tree. Building from source now needs Rust 1.90, and after upgrading, restart your hosts so `ktb mcp` runs the same version as the CLI.

### Added

- `ktb mcp` runs `verify` on a worker thread, so `status`, `recall`, `pack`, `check` and `sync` answer while its checks run (a `pack` during a 30 s check: about 22 ms, where before it waited for the whole check). `plan`, `record` and `digest` sent meanwhile run after it, in the order sent, and a second verify gets an error that starts `verify already running (request N)`. `notifications/cancelled` naming the running verify's request id kills its check's process group (with `[verify] detach = false` on unix only the check's shell, and the error says what it started may still run): the verify replies with an error that starts `verify cancelled:`, commits nothing and records no outcome. A commit that has already started runs to its end. (#353)
- `[verify] commit_timeout_s` (default 300 s) limits how long `git commit`, its hooks and commit signing may run in `verify --commit`, and in the revert commits of `reject --revert` and `plan --close --revert`. Past the limit, on Linux and macOS, git gets SIGTERM, then SIGKILL after 2 s. When ktb has no terminal, as under MCP, git's whole process group gets the signals, so its hooks are stopped too; with a terminal only git is, so a passphrase prompt still works. On Windows git is killed outright. verify then fails naming the setting and puts back what it staged, and a revert says nothing was reverted. If the commit landed before a `post-commit` hook hung, verify passes and says so in `flags`. Before, a hook or signing prompt that never ended held verify, and the MCP server with it, until something killed it. (#334)

### Changed

- The minimum Rust version is now 1.90 (was 1.85). To `cargo install` ktb on Rust 1.85 to 1.89, update your toolchain first. (#307)
- `ktb run` reports a stopped task's `stash` by the stash commit's sha instead of `stash@{0}`, which pointed at the wrong task's work once two tasks had stopped in one run. A goal run's `stashes` entries now read `<sha> ktb: stopped ...` instead of `stash@{N} ...`. Restore with `git stash apply <sha>`: `git stash pop` does not accept a sha. (#332)
- `ktb init` now fetches the embedding model after it writes its files (not on `--dry-run` or for a local model folder). Its reply gets an `embeddings` field: `on (<model>)` or `off (model not fetched: <why>; run ktb sync)`. A failed fetch is a note, never an init failure. The sync that `pack`, `recall --text`, `plan`, `verify`, `check` and `import` run first now tries a missing model at most once an hour, with a 3 s connect timeout, 30 s a file, no retry, and without waiting for another ktb's fetch. `ktb sync` and the MCP `sync` tool keep the full limits and try whenever the model is missing; `ktb doctor` stays offline. `pack` on a network that never answers: about 33 s → 3 s. (#349)
- A sync with nothing to do, the one `pack`, `recall --text` and `plan` start with, takes no write lock, reads no record and loads no model. `recall --text` and `pack` reuse the model their sync loaded, and the MCP server keeps it between calls. On 400 records: a no-op sync 45–51 → 34 ms CPU, and 8 parallel `recall --text` 338–737 → 124 ms wall. (#344)
- On unix the MCP server keeps parsed records between tool calls and parses a kind again only when its folder listing changes (size, mtime, inode or ctime); a symlinked `.ktesio` or kind folder is parsed on every call. On 400 records, the median `status` call after the first: 68–97 → 30–33 ms. Other platforms still parse on every call. (#329)
- The citation scans that `sync` and `verify` run for status moves reuse the per-file cache in `.ktesio/cache/scan` and grep only the files that changed. On a 76 MB tree, `ktb sync` after pulling 5 commits: 1.48 → 0.18 s. The full `git grep` still runs off unix, when an attributes file sets `filter`, `working-tree-encoding` or `ident`, or when `core.attributesFile`, `GIT_CONFIG_*` or `GIT_ATTR_SOURCE` is set. (#317)
- verify, check and digest list changed files with one `git status`, which writes refreshed entries back to `.git/index` (`GIT_OPTIONAL_LOCKS=0` turns that off), so a fresh clone's files are no longer hashed again on every verify. Git processes: check 5 → 3, digest 6 → 4, verify 8 → 6, `verify --commit` 18 → 16. A file whose staged change was undone in the working tree now counts as changed. (#341)
- verify builds its check cache key from `git diff --raw` with external diff tools and textconv off, so a repo's `diff.external` never runs and a large change produces no patch text: on a 40 MB change, 91 MB of git output in about 2 s → 82 bytes in 0.1 s. A changed file verify can't read runs its checks uncached. Cached passes miss once after upgrading. (#343)
- `plan` sizes its tasks before it opens its write transaction and reads the `files` table once instead of once per task. On a 50,000-file index, a 10-task plan held the write lock 0.9–2.1 s → 24–126 ms, and the whole plan took about half as long. (#321)
- `ktb record intent --map-status ... --write`, and a sync that writes many status moves, no longer parse every intent again for each restatement. Restating 100 of 300 intents: 34,950 parses (11.7 s) → about 300 (0.3 s). (#315)
- `digest` counts as an assumption's rollbacks only the commits whose `Ktesio-Assumption:` trailer names exactly that id, the same commits `reject` lists or reverts: a longer id that starts with it (`asm-xy` for `asm-x`), or a mention outside a trailer, no longer counts. `reject` now also finds a trailer with no space after the colon. The counts take one `git log` pass: `digest` on 5,000 commits with 20 assumptions, 0.73–0.91 → 0.16–0.22 s. (#322)
- A goal run's watcher reads each call's usage once per output line instead of re-reading all the output every 2 s: on 20 MB of output, 117–176 → 0.5 ms CPU per tick. While a call runs, a `ktesio-usage:` line now counts toward the goal's cap only once its newline is printed; the usage reported when the call ends is unchanged. (#350)
- Contributors: `scripts/cold-start.py` also times `ktb status` and `recall <id>` on 400 generated records and fails when the `status` median reaches 30 ms CPU (80 ms on macOS; `COLD_START_CPU_LIMIT_MS` overrides it). `scripts/bench-pack.py` adds measured-only lines for a no-op sync and 8 parallel `recall --text` calls. (#313, #316, #354)
- Contributors: new guards. `tests/spawns.rs` holds every command to an exact number of git processes, `tests/temp_cleanup.rs` fails a test file that makes temp folders without a `Drop` guard (before, about 7,000 folders, 634 MB, piled up in `$TMPDIR`), a test pins that recall never answers with a superseded record, and a flaky blob-scan test is fixed. New CI jobs check the workspace on Rust 1.90 (`cargo check --all-targets`) and run the Windows process-tree tests on `windows-2025`. (#307, #308, #310, #318, #351, #352)

### Fixed

- Ctrl-C, SIGTERM or SIGHUP during `ktb verify`, `ktb run` or a goal run now reaches what ktb started, and ktb exits 128 plus the signal (130, 143 or 129). A running check's process group is killed; agents' groups get SIGTERM, then SIGKILL after 10 s (15 s for a goal session). The interrupted attempt is not verified and records no outcome, its work stays in the tree, spend is settled, the slice or goal run is marked `stopped`, and the reply shows the task as `interrupted` with an `interrupted` field naming the signal. An MCP client that closes stdin mid-check has the check killed and the server exits 129. A signal ignored at start, as under `nohup`, stays ignored; with `[verify] detach = false` only the check's shell is killed. Before, a quiet check or an agent kept running with no parent, its spend rows open and the goal run marked `running`. (#326, #338)
- `ktb run` no longer hangs when a host exits and leaves a background process holding its output (`sleep 300 &` in a wrapper script). On unix what is left in the host's process group is killed, and the wait for its output is capped at 5 s. (#333)
- On Windows, a check stopped at its timeout or because an MCP client closed stdin, and an agent stopped at its time limit, on a stall or by a goal session's watcher, is now ended with its whole process tree (`taskkill /T /F`), not only its direct child. A goal run's pids file works there too: each line holds the process's start time, so a reused pid is left alone. (#351)
- `ktb run` stops on a host failure (a host that can't start, a model API error with a status, or an exit without success that printed no output tokens and changed no file: an outage, a rate limit, a spent quota) without verifying the attempt. No outcome or attempt is recorded and there is no retry or escalation; the task reads the new status `unavailable`, the slice stays open, the reply's new `stopped` field says `host unavailable: <error>`, and ktb exits 1. When verify itself fails, the task reads `error` and `stopped` says `verify failed: <error>`. Before, an outage used up the task's three attempts and skewed tier routing. (#345)
- A second `ktb run` in the same checkout exits at once with code 3 and names the pid that holds `.ktesio/cache/run.lock`, which the OS frees however that ktb exits. A re-plan during a run no longer aborts it: a dropped task reads `removed`, a running one records no outcome and has its work stashed as `ktb: removed <task>`, and the run passes only when the slice still has tasks and all are done. It never reopens a closed slice. (#347)
- A goal run whose ktb died no longer stays `running`. The next goal run and `ktb run --answer` mark it `error`, close its open spend rows and kill the agents its pids file lists, and `ktb status` stops asking its cap question. A goal run started by 0.0.34 or older took no lock, so it is left alone. A call another run of the goal left open now counts as unreported, so a run capped only in USD stops on it, as the budgets docs say. (#342)
- A damaged `.ktesio/cache/index.db` fails every command that reads the index or run state (`sync`, `pack`, `plan`, `verify`, `run` and the rest) with exit 3 and an error that names the file and the remedy: stop ktb, move `index.db` with its `-wal` and `-shm` into a new `damaged-<time>` folder, then run `ktb sync`. `status` still answers, without run state. `ktb doctor` checks every page, shows the index row as `no` and exits 3, where it reported `ok: true`, and no longer suggests deleting `.ktesio/cache/`, which holds run state that can't be rebuilt. ktb never moves or repairs the file itself. Before, commands said only `database disk image is malformed`. (#339)
- verify writes a task's outcome, status, assumptions and slice status in one transaction after its commit. A task whose commit landed without that state (a crash in between) passes on the next `verify` from its `Ktesio-Task:` trailer on HEAD, with that commit's sha and a `healed:` flag, running nothing and counting no attempt. Before, it failed with `the task's work is missing`. A reverted commit doesn't count. (#337)
- verify keeps at most the first 1 MiB and last 4 MiB of a check's output, joined by a `[ktb: N bytes of output left out]` line. With a check that printed 500 MB, peak memory: about 1,003 MB → 7.8 MB. (#348)
- `ktb verify --commit` waits while another git holds `.git/index.lock`, up to 3 s for staging and 10 s for the commit, where before it failed at once with `git add failed`. A lock that stays held ends in an error that names the lock file and says a sibling's commit hook may hold it, in any git locale. (#325)
- A failed `ktb verify --commit` unstages only the paths it staged, so paths another session staged meanwhile stay staged and git's cached file stats survive. The index is now also restored when staging fails partway. (#328)
- The run loop's stall probe runs `git --no-optional-locks status`, so it no longer takes `.git/index.lock` or rewrites the index while an agent runs `git add` or `git commit`. On git older than 2.15, stall detection is off. (#335)
- A ktb killed while holding `.ktesio/cache/moves.lock` or `vet.lock` no longer makes every later status-move writer wait 30 s and fail: both are now OS locks the OS releases when their holder exits, and a lock still held when the wait runs out names the holder's pid. After upgrading, restart your hosts so `ktb mcp` runs the same version as the CLI, because 0.0.34 or older treats the file as held. Don't remove `moves.lock` or `vet.lock` by hand. (#307)
- `ktb record intent --supersedes X --state S` takes the moves lock before it reads the records, so a status move written at the same moment by `sync` or `verify --commit` can no longer give X two live successors. A move written first is followed and `resolved_from` names the id you gave. If the lock is still held after 30 s, the command writes nothing and fails. (#311)
- When `sync` cannot save its moves mark (`.ktesio/cache/moved`), it says so in a new `warning` field (a `warning:` line in text output) and keeps the old mark, so the next sync reads those commits again. Before, a full disk could leave the mark empty and the next sync silently skipped their moves. A mark that is a symlink is neither read nor written. The `ktb-sync` skill passes the warning on. (#312)
- ktb sessions that start at once without the embedding model no longer overwrite or delete each other's download: one fetches under an OS lock, the others wait and load its copy, and each file downloads to `<file>.part.<pid>`. (#340)
- Switching `[index] model`, or replacing the model file, re-embeds every symbol, module and record on the next sync. Before, unchanged rows kept the old model's vectors and recall quietly fell back to its no-model ranking. (#336)
- The MCP server opens the cache again when `.ktesio/cache/index.db` was deleted (`rm -rf .ktesio/cache`, `git clean -fdx`), replaced or swapped for a symlink. Before, it went on writing slices, tasks, outcomes and spend into the deleted file. (#324)
- `ktb mcp` reads `ktesio.toml` on every tool call and parses it again when its text changed, so edits to `[verify]`, `[index]`, budgets or tiers apply without restarting the session. While the file doesn't parse, each call fails and names `ktesio.toml`. (#330)
- A sync that fails after writing the index no longer leaves `pack` serving an old pack: the index writes, the generation bump and clearing the pack cache commit together. (#323)
- Two syncs running at once no longer index a new file's symbols twice, and a removed file is deleted by its path, so a file added at the same moment is kept. (#327)
- Sync catches a same-size edit made in the same second as the previous sync on filesystems with one- or two-second timestamps: such a file is hashed again on the next sync. (#331)
- Recall's order no longer depends on `--limit` and `--skip`: each page is a slice of one order. Before, `recall --text "<q>" --limit 1` with no model could return nothing when superseded records held the top places. (#319)
- verify no longer counts a test that cites `#ac10` as citing `ac1`, also with `color.ui=always`, and a binary file no longer counts as citing a check. It finds the tests for all of a task's checks with one `git grep`. (#346)
- `plan` no longer fails with `state: integer overflow`, or hangs, on a teammate's bad `.ktesio/learned/<member>.toml`. A learned file is skipped if it is not a regular file, is over 256 KiB, doesn't parse, or has a row counting more than 1,000,000 outcomes. Each skipped file is named in `warn` as `team file <path> skipped: <why>`, and a linked `.ktesio/learned` folder is not followed. (#320)
- `ktb init` no longer replaces a rules or MCP file it cannot read (AGENTS.md, CLAUDE.md, `.mcp.json`, `.agents/mcp.json`, `.codex/config.toml`) with one that holds only the Ktesio Build block; before, an AGENTS.md saved as Windows-1252 lost all its rules. A missing file still counts as empty. Any other read error stops init with exit 3 and `<file>: <error>; ktb init leaves it alone`, and `ktb doctor` marks the file `unreadable:` and says to save it as UTF-8 or move it aside. (#306)
- `ktb init` and `ktb import` write AGENTS.md, CLAUDE.md, the MCP configs and `ktesio.toml` to a temp file and rename it into place, so a crash or full disk leaves the old file or the new one, never half of one. A linked CLAUDE.md stays a link, a file keeps its permissions, and errors name the file. `import` stops and names `ktesio.toml` when it can't read it, where before it overwrote it. Rewriting a read-only record file under `.ktesio/` now fails and names it, where before it was replaced. (#309)
- `ktb update` accepts a Homebrew upgrade when Homebrew keeps old versions (`HOMEBREW_NO_INSTALL_CLEANUP`), instead of exiting 3 with "the Homebrew package may lag". It checks the linked `ktb --version` first, so an upgrade that left the old binary linked is still a failure. (#314)

## [0.0.34] - 2026-12-12

A security pass: a cloned repo can no longer reach outside itself through links, crash the MCP server with a bad model, write terminal control sequences to your screen, or hand ktb a cache it made. Each command parses the records once, and superseding a decision lists only the commits that cite it.

### Changed

- Superseding a decision (`ktb record decision --supersedes`) lists in `built_on[].commits` only the commits that touch its paths and cite it: they change a record that cites it, or their message names it or an intent tied to it. The other commits that touch its paths are counted in a new `path_only` field, with the newest three in `path_only_newest`. (#295)
- `status --left`, and `next` in a repo with no intents, leave TODO markers, skipped tests and unchecked boxes under an `[index] skip` path out of tree signals. Citations of checks there still count. (#298)
- A cache that git tracks (`.ktesio/cache/index.db`) is no longer opened as trusted. The first write command moves it to `index.db.from-git`, starts a new cache and says so on stderr: `git rm -r --cached .ktesio/cache` untracks it. A cache this machine didn't make is checked once with `git ls-files`. If git can't answer, the cache is set aside as `index.db.unvetted`. Every cache connection sets SQLite's defensive mode and `trusted_schema=OFF`. (#304)
- A `.ktesio` or `.ktesio/<kind>` folder linked outside the repo loads no records: each such folder is listed in `status`'s `invalid` list instead. So are a record file that is a link out of the repo, a FIFO, over 256 KiB or not UTF-8. A non-UTF-8 record no longer fails every command. (#303)
- The embedding model download is capped at 1 GiB a file, `tokenizer.json` at 64 MiB, and https only, with a 600 s limit per try. ktb writes `model.kte` next to a local model folder's files and never deletes them. (#294)
- Each command parses the record files once, reusing the parse while a kind's folder lists the same files with the same sizes and times. CPU time on this repo: `recall --text` 105 → 84 ms, `check` 156 → 132 ms, `digest` 197 → 151 ms. (#296)
- CI and release jobs no longer keep the GitHub token in the checkout where no step needs it. (#299)

### Fixed

- A bad or truncated embedding model no longer crashes `ktb mcp` or sync: every count, shape and offset is checked, and sync carries on without embeddings, as with `model = "off"`. A model file must be a regular file, so a link to `/dev/zero` or a FIFO is refused. A hub model that fails to load is removed from the cache and fetched again. (#294)
- `ktb sync`, `status`, `pack` and the MCP server no longer read a repo file that is a link out of the repo, a device or a FIFO, and a file already indexed through such a link leaves the index. `plan`'s sizing reads at most 32 MiB of a named file. (#303)
- `ktb init` no longer creates skill links in, or removes old `kb-*` files from, a host folder (such as `.claude`) that is a link out of the repo. (#302)
- A goal run signals only real agent process groups from its pids file: a line of `0`, `1`, a word, or ktb's own pid or group is skipped. Before, a line `1` killed every process of the user at the end of a session. (#300)
- Human screens (`digest`, `status`, `recall`, `plan` and the rest) and the digest's `text` drop control characters and bidi or zero-width characters, so a commit subject or record title can no longer set your clipboard, clear the screen or retitle the terminal. JSON fields keep their text as stored. (#301)
- The docs say the MCP `verify` tool takes a `"timeout": N` its schema doesn't list, and that `KTESIO_VERIFY_TIMEOUT_S` sets it for every call. (#297)

## [0.0.33] - 2026-12-12

`verify --commit` no longer commits past the files its checks ran with.

### Fixed

- `ktb verify <task> --commit` now holds a planned task's commit (`next: pause`, no attempt counted, nothing staged) in two more cases, as it already did for a left-out tracked change. `git add` the task's own and verify again.
  - It would leave out a file new since the slice was planned that the commit's own lines name as a path or module, the way an import does (`from "./settle"` for `settle.ts`, or a folder's `index`, `mod`, `lib`, `main` or `__init__` file).
  - It would leave out a change citing one of the task's checks (`int-…#acN`). This applies to a commit of records alone and to a follow-up too, so a commit can no longer claim checks without the tests behind them.

  Prose, images, logs and build output (`dist`, `build`, `out`, `target`, `coverage`) count for neither. Before, `ktb run` counted such a task done and moved on, so the commit didn't build on its own, or the tests stayed uncommitted when the slice passed. (#291)

## [0.0.32] - 2026-12-12

You can change direction mid-build. A new `ktb-pivot` skill walks it end to end. `status` names a slice that a rewritten intent left behind. `plan --close` lists the slice's commits and backs out only the ones you name. Superseding a decision shows what was built on it.

### Added

- The `ktb-pivot` skill, for when you say "do it differently", "drop that" or "change of plan" mid-build. It walks the change in seven steps:
  - read `status` and the slice;
  - supersede the intent and decisions that changed, showing what was built on them;
  - re-plan the slice after a status move, or close it after a rewrite;
  - revert only the commits you name, none by default, and fix partial changes forward;
  - then run `ktb-build` on the new intent.

  `ktb init` installs it for every host. (#288)
- `ktb plan --close SLICE` (and the MCP `plan` tool with `slice` and `close`) lists the slice's live commits in `commits`, as `{sha, subject, task}`, newest first. Revert commits and commits already reverted are left out. Nothing is reverted. (#286)
- `ktb plan --close SLICE --revert SHA` (repeatable, CLI only) reverts exactly the named commits in one commit, with `Ktesio-Slice:` and `Ktesio-Reverted:` trailers. It keeps `.ktesio/` as at HEAD and counts their outcomes as wasted.
  - It is refused, before any change, for an unknown slice, a sha that isn't one of the slice's live commits, a commit already reverted, a merge commit, a dirty tree, a git operation in progress, or a revert that would overwrite an ignored local file.
  - A conflict or a refused commit leaves the tree as it was.
  - Listing and reverting read the branch's own commits, so do them before a squash merge. (#286)
- `ktb record decision --supersedes DEC` (CLI and MCP) replies with `built_on`, read-only. It lists the commits on HEAD that touch the old decision's `paths` since it was added, and the unfinished tasks whose files fall under them, bounded at 50 each. A `note` says when git or the run state couldn't be read. (#287)

### Changed

- `status` names an open slice whose intent was rewritten with another body, instead of dropping it silently:
  - `next` is `ktb plan --close <slice>`, and `why` names the old and the live intent.
  - `status --left` gives `left.slice` the new fields `done`, `unfinished`, `stranded` and `live`.
  - A slice whose unfinished tasks are only stopped or failed is named too.
  - Re-planning such a slice onto the new intent is refused. (#285)
- `reject --revert` shares the revert helper with `plan --close --revert`:
  - it stages only its own "Rejected:" decision, never other untracked records;
  - a record a reverted commit deleted stays deleted;
  - a refused commit keeps the decision file;
  - its commit gains a `Ktesio-Reverted:` trailer. (#286)
- The recall benchmark's hit@5 floor is 84% (was 86%), because one edge question moved when the course-correction records landed. With no model it measures 69%, so a broken model still fails. (#285)

### Fixed

- A slice stranded by an intent rewrite no longer fires `slice-closed` or `task-stopped` status moves on the rewritten intent, whether it is closed or its last task is verified. (#285)

## [0.0.31] - 2026-12-11

`verify --commit` commits only a task's own paths, works on a slice's task from another worktree of the branch, and follows an intent to its new id after a status move. `record` refuses a long title instead of cutting it into the body, a rejected assumption's decision says it does not hold, and a triage verdict routes only the task it was given for.

### Changed

- `ktb record` refuses a title over 120 bytes, or of more than one line, with a usage error (exit 2) that names the limit, and writes nothing. It used to cut the title at a word and open the body with the rest. The reply no longer has `moved`. Import still cuts a long document heading, so a re-import changes no record. (#275)
- `ktb reject` writes a decision that opens with `Rejected <id>: "<title>" does not hold.`, gives the note under `Instead:`, and keeps the assumption's text only as a quote under a line that rules it out. It used to restate the rejected text as if it held. (#274)
- A `ktb-triage` verdict sets the tier and effort of the task it was given for only. A later task of the same kind still skips triage, takes the tier its own signals give, and its `why` names the triaged task. Verdicts stored by kind before this release are no longer read, so the first boundary task of each kind is triaged once more. (#276)
- A free-text `verify --commit` leaves out empty `Ktesio-Task:` and `Ktesio-Slice:` lines, and writes `Ktesio-Review:` only on a slice's commits. A records-only commit about one committed intent with checks names it in `Ktesio-Intent`. `digest` lists commits by `Ktesio-Task`, so free-text commits no longer show under Built. (#281)
- A follow-up on a done task that changes only records and prose (`.md`, `.markdown`, `.rst`, `.adoc`) takes its review lenses from those files alone, not from the code its task planned. (#282)

### Fixed

- `verify --commit` on a planned task no longer commits what others staged. A path staged while the checks ran, or one a task beside it in the same parallel group names, stays staged, goes in `left_out`, and is flagged. A path staged by hand that no such task names is still the task's. (#277)
- `verify` in another worktree of a branch takes a task that the branch's commits name with `Ktesio-Task:` but that its own run state lacks, as `status` names it under `review`. It commits a follow-up scoped to the files the slice's commits changed, and reads or writes no other checkout's run state. (#278)
- After a status move restates an intent under a new id, the slice follows it: `plan`, `verify` and `status` read the live id, `verify` asks for tests that cite it (any id in the status-only chain still counts) and writes it in `Ktesio-Intent`, and `status` keeps the open slice instead of offering a second one. `plan` and `verify` say what they carried in `slice_intent`. (#279)

## [0.0.30] - 2026-12-11

`recall` ranks the record a question asks about higher, with room above the benchmark floor. A follow-up commit says when it carries records along with its files, and `plan` warns when a check runs part of a test suite whose coverage threshold would fail it.

### Changed

- `recall` and a pack's records embed a query's content words for the vector search, the same filter the text search ranks on, instead of the whole question: question and stop words no longer pull every query towards the same records. Recall hit@1 on this repo rises from 62% to 67%; with no model nothing changes. (#261)
- A follow-up commit from `verify` that holds `.ktesio/` records along with other files counts them after the file names, `Follow-up fix in adr-0009.md and a decision: <goal>`, and lists each record's id and title in the body under `Records in this commit:`. Names that would push the subject past 72 bytes are dropped and the count stays. (#262)

### Added

- A `plan` warning when a task's check runs part of a vitest, jest or pytest suite (a test file, or a filter by name or change) whose config sets a coverage threshold with coverage on: the part run falls under the threshold though its tests pass. The warning names the config and the flag that turns coverage off for one run. The config is looked for where the runner starts; a workspace filter or a directory plan can't follow gives no warning. (#263)

## [0.0.29] - 2026-12-10

`verify` no longer commits less than its checks ran on: it holds a commit that would leave out a tracked change, and it never stages a `node_modules` link. Commit messages no longer cut inside code or repeat a done task's goal. A branch's slice and review lenses are visible from any worktree, and `check` reports a supersede chain that forks into two live records.

### Added

- `ktb status` gives `review` on a branch: the branch's newest slice, its intent, its task ids and the review lenses its commits name, the same in any worktree or clone. `verify --commit` writes the lenses into each task commit as a `Ktesio-Review:` trailer, and `ktb run <slice>` in a checkout without the slice's run state names the tasks HEAD has for it. (#255)
- A `forked-chain` warning in `ktb check` when two or more records supersede one record and their chains end in more than one live record of the same kind, title or source. It names every live end, the end a link reads as, and one `ktb record --supersedes` over all of them as the way out. `records.md` says how to have a link name a live id without orphaning test citations. (#258)

### Changed

- `verify --commit` on a planned task holds the commit (`pass: false`, `next: "pause"`) when its checks passed with a tracked change in the tree that the commit would leave out. It names the changes and gives the message for a hand commit; `git add` the task's own and verify again. (#251)
- Commit messages from `verify` never cut a subject inside a code span, bracket or quote. A follow-up commit names its files only when one or two changed and says it follows a done task, and a commit of records alone takes its subject and body from the records' titles. (#257)
- The `ktb-build` skill says a call's `direction` is true or false, and `plan` refuses any other value with a message that names the field, over the CLI and MCP. (#256)

### Fixed

- `verify merge --commit` no longer commits an untracked link named `node_modules` (or `__pycache__`, `.pytest_cache`) that a folder ignore rule doesn't match. Such droppings are named in `left_out`, and after a commit a flag says to ignore them. (#248)

## [0.0.28] - 2026-12-09

A SpecKit re-import into a repo where you superseded the imported records by hand no longer reports them as changed, or splits a settled spec again. `verify` can conclude a merge under a message you give, and a `stale` finding says how to confirm a record that still holds.

### Changed

- `ktb verify merge --commit --message TEXT` (MCP `message`) concludes a merge in progress under that message instead of the one git prepared, still with no trailers but `Ktesio-Warn`. Before, a message during a merge was refused. Without one, the merge keeps git's message as before. (#240)
- A `stale` finding from `check` and the digest ends with the command that answers it when the record still holds: `If so: ktb check --confirm <id>`. (#239)

### Fixed

- `ktb import` (SpecKit or BMAD) leaves records you superseded with a hand-written `history` decision as they are: a re-import's dry run no longer reports them `changed` with empty `changes`, and no longer cuts a spec you settled into new part intents and a `Dropped:` decision. A document the importer itself dropped is still revived when it reads live again. (#236)

## [0.0.27] - 2026-12-09

The ktb-build skill's steps now work as written: `plan` takes a slice with only triage verdicts, or the slice alone, and `pack` takes a planned task id. Assumptions no longer go `stale` when a changelog or a shared ledger changes. A new `[check] shared` key in `ktesio.toml` names more such files; a ktb older than 0.0.27 refuses a `ktesio.toml` that has it.

### Added

- `[check] shared` in `ktesio.toml`: paths or globs that every slice appends to, such as a deferred-work ledger. Assumptions leave them out of their `paths`. (#232)

### Fixed

- `plan` with a `slice` and no `tasks` or `calls` re-plans that slice as it stands. Tasks keep their ids, and `triage` verdicts apply by index or task id. Before, the call was refused with "plan needs tasks or calls". The ktb-build skill sends it with triage verdicts, and again after a card is answered. (#231)
- `pack` with a planned task id (`tsk-…`) packs that task. The Task section has its goal, kind, tier, files, check, intent and the acceptance checks it covers. Its files are the scope, and its intent, linked records and assumptions are named. An unknown task id is refused. Before, the id was read as free text, which gave an unrelated pack of about 60 KB. (#233)
- An assumption's `paths` leave out `.ktesio/`, changelogs and release notes, and `[check] shared` files. So a new changelog entry no longer makes every assumption of its slice `stale`. `ktb reject` writes its "Rejected: ..." decision with no `paths`. Records already written are unchanged. (#232)

## [0.0.26] - 2026-12-08

A plain `ktb init` in a repo already set up now keeps that repo's hosts: run after an upgrade, it no longer adds OpenCode, or any host whose CLI is on the machine, to a repo that never chose it. Add a host with `ktb init --host`.

### Fixed

- `ktb init` with no `--host` covers the hosts in `ktesio.toml`'s `[tiers.<host>]` tables when the repo has any, and every detected host only in a repo with none. A host detected since setup is named, not added: `not_added` with `--json`, and a hint with the `ktb init --host ...` command that adds it. `ktb doctor`'s list of what init would change follows the same rule. (#226)
- `ktb check` no longer gives a `stale-citation` for an intent restated only in status (`ktb record intent --supersedes ID --state S`, or a move): its body and checks are the same, so citations of the old id still hold, as `status` already counted them. A restatement with another body is still reported. (#224)

## [0.0.25] - 2026-12-08

OpenCode 2 or newer is a fifth host. Run `ktb init --host opencode` in a repo to add it; everything it writes sits under `.opencode/`. With no `[run] host`, `ktb run` still takes the first host, alphabetically, that can run headless, so a repo with both opencode and zcode tiers now runs on opencode: set `[run] host` to keep zcode.

### Added

- OpenCode as a host. `ktb init --host opencode` writes the ktesio MCP entry and the tier agents in OpenCode's V2 config under `.opencode/`, changing only `type` and `command` of an existing ktesio entry and keeping comments, other keys and line endings. `ktb run` drives `opencode run` headless with each tier's model and effort, keeps the shell deny list through `OPENCODE_CONFIG_CONTENT` (merged into one the user set), reports tokens and USD from its step events, and fails an attempt on an `error` event with its message as the reason. `ktb doctor` marks an OpenCode older than 2 `partial`, and an MCP entry with extra keys too. The Hosts page has an OpenCode section. (#220)

### Fixed

- When `ktesio.toml` has a field this ktb doesn't know, the error says an older ktb may need updating (`ktb update` or a moved mise pin, then a session restart so its MCP server starts the new ktb). (#218, closes #217)
- `ktb-build` asks a plan card's questions with the host's question tool and stops, instead of printing them and going on. `plan` refuses a `recommend` that isn't one of its call's options, drops empty options, and its card lists the recommended option first, once. (#219)

## [0.0.24] - 2026-12-05

A repo defines its own intent statuses, and ktb moves intents through them. A `ktesio.toml` with `[[status]]` needs ktb 0.0.24 or newer: an older ktb, including the global install the MCP server runs, refuses the file. Pin ktb with mise and update the global install before adding the table. A first BMAD import adopts BMAD's statuses and writes that table; pass `--no-statuses` to keep the built-in four. Repos without `[[status]]` behave as before.

### Added

- `[[status]]` tables in `ktesio.toml` name a repo's own statuses (name, label, description, aliases) with flags: `done` (finished: never offered next, unblocks dependents), `active` (being worked on: resumed first) and `next = false` (held). Without the table, the built-in open, in-progress, on-hold and done apply. A built intent is never rebuilt, whatever its status. `ktb record intent --supersedes ID --state <name>` takes the names and aliases, and `ktb record intent --map-status [OLD=NEW ...] [--write]` rewrites old status tags after a dry run. `status --json` lists the statuses with counts, `digest` shows a Statuses table, and `check` warns `status-undefined` and `status-behind`. A new Status rules page documents it all. (#213, refs #203)
- A status's `on = { <event> = "<status>" }` moves an intent when ktb sees one of seven events: `planned`, `committed`, `checks-cited`, `built`, `deps-done`, `slice-closed`, `task-stopped`. Moves are edge-triggered, so a person's move back stays. They are written as restatements marked `moved-by-ktb` with a `Moved:` line, in the task commit for `verify --commit`, and left in the tree by `plan`, `sync` (which also catches commits ktb didn't make) and `record --state`. Replies list them in `moved` (`deps_moved` for `record --state`), and `digest` shows a Moves table. (#214, refs #203)
- The BMAD import maps source status words to the repo's names and aliases, lists words it can't match in `statuses.unmatched`, and keeps a ktb move like a hand state while the document's word is unchanged (`kept: "ktb"`). A first BMAD import adopts BMAD's Story Status legend as `[[status]]`, with guards: names ktb would refuse are left out, a table that wouldn't load is never written, and the reply's `statuses.needs_ktb` and a warning say older ktb then refuses the repo. `--no-statuses` opts out. (#215, closes #203)

## [0.0.23] - 2026-12-04

Restart the host's MCP server after upgrading. A repo migrated from BMAD should run `ktb import --from bmad --dry-run` before its next import: records two branches imported apart are retired once, and deferred-work entries with a `resolved:` line come back done.

### Added

- `ktb check` warns `stale-citation` for each tracked file outside `.ktesio/` that cites a superseded record, naming the live record. It skips import sources, dated files, changelogs and globs listed in `[check] keep_citations`; a ktb older than this release refuses a `ktesio.toml` with `[check]`. (#206, closes #199)
- `SHA256SUMS` is attested with the release archives, and the install guide shows how to verify a download with `gh attestation verify`. (#204, closes #198)

### Fixed

- `ktb mcp` acts on the checkout the session works in, read from the client's MCP roots on each call, not the folder the host started it in; a session in a git worktree no longer writes records or commits into the main checkout. (#210, closes #207)
- A story state set by hand (`record intent --supersedes ID --state S`, tagged `state-by-hand`) survives re-import while the document still says what it said before; the conflict is listed with `kept: "hand"`. A new status in the document wins. (#202, closes #194)
- One import settles what its dry run reports: one record stands for each source place, links name their live head, and `unlinked` lists links nothing answers. (#208, closes #200)
- A deferred-work entry with a trailing `resolved: <what> <date>` line imports as done. (#209, closes #201)
- A new record file no longer makes a decision whose `paths` cover its folder `stale`, or undoes its `check --confirm`. (#205, closes #196)
- When a story file takes over an intent written by hand, `text_dropped` lists the epics lines no live record keeps, and an edit to such a story's epics section makes its epic `changed`. (#197, closes #192)
- `verify --commit` joins its trailers to a message's last trailer block by git's rules, so the caller's trailers and ktb's are all read. (#195, closes #193)

## [0.0.22] - 2026-12-02

### Changed

- `ktb digest` text is Markdown: tables for built commits, assumptions, drift (grouped by changed file), open questions, failures to learn from and cost, each headed with its count and what it asks, and a last section of up to five suggested actions drawn from what the digest holds. Long subjects and titles are cut at a phrase. The JSON fields are unchanged. (#189)
- `ktb record intent --supersedes ID --state S` still reads nothing from stdin and keeps the old body, but sets that body's own `Status:` lines to the new state, and the reply says `"body":"kept"` with the command that records a new body. Other options are refused with that command named. (#188, closes #186)

### Fixed

- Once `ktb verify --commit` has committed, a later failure updating the cache (an index another ktb version rebuilt meanwhile, or run state) goes in `index_error`; the reply keeps `pass`, the commit and exit 0. Every index sync checks the schema again, not only when the cache is opened. (#190, closes #187)

## [0.0.21] - 2026-12-02

A repo migrated from BMAD should run `ktb import --from bmad --dry-run` before its next import: most deferral records come back `changed` once, to link the spec or story they came from, and a grouped ledger entry comes back as one intent per item. A story check that opened with a dated label comes back `changed` with the label left out, under the same number.

### Added

- The import reply lists in `tracker.conflicts` each story whose own file and tracker row name different states. The file still wins; the line says which side to fix. (#182, closes #172)
- Each deferral links its spec, story or PRD intent with `touches:`: the file its `source_spec:` names, else the one document its section heading names. `ktb recall --from <story>` lists the story's deferrals. (#184, closes #175)

### Fixed

- A check whose paragraph opens with a bold dated label (`**AMENDED 2026-08-17 (…):** The writer…`) takes the requirement after the label; an earlier import's check keeps its number. (#183, closes #173)
- A ledger entry that groups several items becomes one intent per item, each with its own status, so resolving one item no longer closes the rest. (#184, closes #176)
- A status line separated from its entry by a blank line, indented under it or opening with a status word and a date, attaches to that entry; one with no entry before it is listed in `orphans`. (#184, closes #177)
- `ktb record --link` names the accepted relations when it refuses one, and the closest one for a near miss; `ktb record --help` lists them. (#178, closes #174)

## [0.0.20] - 2026-12-02

Nothing is rewritten on upgrade: existing records gain a commit pin and a section digest only when their document next changes.

### Added

- `ktb import` names each record's document as `path at <commit>`, the first `--source-ref REV` (new, repeatable) or `HEAD` whose file holds the text it read, so `git show <commit>:./<path>` finds it after the document is deleted. A document no commit holds keeps its plain path and is listed in `unpinned`. The pin is not part of the record's hash. (#169, closes #167)
- When a story's own file takes over its record, the dry run lists the lines of its epics-file section that no record holds in `changes.text_dropped`, printed as `drops epics text:`. (#170, closes #168)

### Fixed

- An edit to a story's section of an epics file makes the story and its epic `changed`, named in `changes.section`, and `ktb check` warns until the next import. (#170, closes #168)
- A ledger entry over 1,800 bytes keeps every dated status line from its middle, up to 4,000 bytes. (#170, refs #149)

## [0.0.19] - 2026-12-02

`ktb update` no longer writes a repo's installed skills and agents: it replaces the binary, says when the repo is behind, and names `ktb init` to run on the branch that should carry the files (`ktb update --init` keeps the old refresh). A repo migrated from BMAD should run `ktb import --from bmad --dry-run` before its next import: ledger entries longer than 600 bytes come back `changed` once, now hashed whole and keyed by their opening, and later imports are idempotent again.

### Added

- `ktb update --init` runs the new binary's `init` in the repo, as plain `ktb update` used to. (#160, closes #159)
- A plan task of kind `check` that changes nothing passes on its checks, is marked done and commits nothing. (#162, closes #153)
- A commit names each failing `warn` control in a `Ktesio-Warn:` trailer, merge commits included, so a test red by design is recorded as a warn control rather than excused by hand. (#163, closes #158)
- The import reply lists `lines_moved` (documents whose checks moved only in their `(line N)`) and `state_drift` (records left `same` whose status tags differ from the document's). (#165, closes #150, #157)

### Changed

- `ktb update` replaces only the binary. In a Ktesio Build repo it runs `init --dry-run`, lists the files that are behind in `repo.files`, and sets `repo.next` to `ktb init`. (#160, closes #159)
- A ledger entry's key is its opening sentence plus a hash, not its position, so an entry inserted mid-file leaves the others `same`; its hash covers the whole entry, and bodies are kept whole up to 1,800 bytes, then the first 1,200 and last 500. Records written by earlier imports are found by content. (#164, closes #147, #149)
- A story's own file takes over the live intent written by hand for it, keeping its links, subject and check numbers, instead of adding a second intent. (#165, closes #148)

### Fixed

- `record --supersedes` lists in `inherited` the `ref`, `source` and `paths` it carried from the record it replaces, and `--ref ""` drops the ref. (#161, closes #152)
- A ledger entry resolved only in part ("RESOLVED for A … stays open for B") stays open. (#164, closes #156)
- A `## Deferred from: …` heading is used as written, without a second "Deferred from:". (#164, closes #151)
- A check whose only change is its `(line N)` reads `same`, in import and in `check`. (#165, closes #150)

## [0.0.18] - 2026-12-02

The index rebuilds once after the upgrade, since record search changed its tables; run state is kept. A repo migrated from BMAD should run `ktb import --from bmad --dry-run` before its next import: documents with long checks come back `changed` with them whole, and a PRD split into parts by hand comes back `same`.

### Added

- `ktb verify TASK --timeout S`, or `KTESIO_VERIFY_TIMEOUT_S`, sets each check's time limit for one run without editing `ktesio.toml`; `verify merge` takes it too. A check stopped at the limit shows `timeout: true` and says how to give it longer, apart from a failing test. (#142, closes #138)
- `ktb check --confirm ID [--note T]` records that a stale record still holds for the files flagged, in `.ktesio/confirmed/`; `stale` stays quiet for them until they change again. (#137, closes #128)
- `ktb check` warns `ref-changed` when the Markdown or text document a hand-written record's `ref` names changed after the record was committed: the section the `ref` or the record's title names, else the whole file. By default only for documents changed since `HEAD`; `--all` looks at every one. (#136, closes #123)

### Changed

- Record search weighs a record's title, id and subject over its body, drops question words (how, what, why, ...), and embeds a record by its title and prose without its `acN` checks. Recall hit@1 on this repo's benchmark goes from 62% to 69%. (#154)
- `ktb plan` sizes a task by how many files it changes: only six or more make it large, and long files alone make it medium at most. Dependent modules score only for a `refactor`, `rename` or `migration` task or files tagged `public-api` or `schema`. A `docs` or `chore` task takes its floor from `[guard] risk` alone, not from record tags. (#133, #146, closes #120, #141)

### Fixed

- Import keeps each acceptance check whole up to 4,000 bytes, moving a long document's checks into more parts; only a longer check is cut, and the reply counts it in `checks_cut`. A check an earlier import cut keeps its number. (#130, closes #125)
- Import leaves a PRD part to a live hand-written intent whose `ref` names the PRD and whose title names the part's requirement id or section, and links any new part from the hand parent. (#131, closes #122)
- When verify's repo-wide command fails after the task's check passed, each entry in `ran` says why it ran, `failed` names the failing tests, and a full disk, an I/O error or a killed process is reported as `infra` with its remedy. The failure says how to commit the held work. (#145, closes #139, #143)
- `ktb plan` given free text as `intent` prints the `ktb record intent --title '...'` command that records it, ready to paste. (#144, closes #140)
- `ktb plan` sizes a named file the index doesn't hold (a new file, a record under `.ktesio/`) from the working tree, instead of as 0 lines. (#133, closes #120)
- A `source-changed` finding says whether the document changed since import or this ktb reads it differently. (#135, closes #124)
- `ktb doctor` shows the version of the `ktb` on PATH, says when it is behind the latest release, and names a newer install it shadows. (#132, closes #126)
- A record over the 8 KB body cap is refused with its size and how to split it for its kind. (#134, closes #119)

## [0.0.17] - 2026-12-01

### Fixed

- A `.codex/config.toml` deleted on a branch that was later merged into a main that never had it counts as deleted again. `ktb init` with a `--host` list that leaves codex out no longer names codex as behind, and it records the new version in `.ktesio/installed` without writing the file back. (#121)

## [0.0.16] - 2026-12-01

A repo migrated from BMAD should run `ktb import --from bmad --dry-run` before its next import. A story whose acceptance heading opens with a dated provenance note, or that keeps a superseded criterion for the record, comes back `changed`: the check keeps its number with the requirement as its text, and a withdrawn criterion's check is listed as dropped.

### Fixed

- An `AC<n>` or requirement heading's check takes its first paragraph that does not open with a dated bold label such as `**ADDED 2026-08-17**`, so it states the requirement rather than where it came from. An `AC<n>` heading the story withdraws (its title opens with `Superseded`, `Withdrawn` or a bracketed note saying superseded, withdrawn or kept for the record, or is struck through) gives no check. (#116)

## [0.0.15] - 2026-12-01

A repo migrated from BMAD should run `ktb import --from bmad --dry-run` before its next import. A story with lettered (`AC2b`) or bold-labelled (`**AC11a** —`) criteria comes back `changed` with the checks it was missing. An intent whose checks were restated by hand keeps their numbers, and the dry run lists any hand wording the source's text replaces as `drops check:`.

### Fixed

- A BMAD story's `### AC2b` headings and `**AC11a** —` paragraphs outside its Acceptance Criteria section are checks, in a story whose criteria carry ids. On a rewrite, a check that matches the old record keeps its number and new checks take unused numbers; a check reworded in the source now takes a new number. The dry-run text prints a `drops check:` line for each check a rewrite removes. (#114)

## [0.0.14] - 2026-12-01

### Fixed

- `ktb record intent --supersedes ID --state S` reads nothing from stdin, so it no longer hangs in a non-interactive shell whose stdin stays open, such as an agent's. The restated intent keeps the old body, and `--title` still renames it. A body piped into `--state` used to replace the old one and is now ignored; to change the body, record the intent again with `--supersedes` and the body on stdin. (#111)

## [0.0.13] - 2026-12-01

A repo migrated from BMAD with an earlier ktb should run `ktb import --from bmad --dry-run` before its next import. Long story intents come back `changed`: their notes and fragments are no longer checks, and a head can retire the parts it no longer needs. PRD and epic parts may come back with renumbered checks only.

### Changed

- A BMAD story file's checks come only from its acceptance criteria: an `Acceptance Criteria` heading, the AC headings under it, or an `**Acceptance Criteria:**` block. Dev notes, review findings, tasks and wrapped fragments are no longer checks. A file without acceptance criteria reads as before. Check numbers are unique across a head and its parts, so a citation names exactly one check. A dry run marks a rewrite whose only change is renumbered checks (`numbers`), and the parts a head now retires (`retires`). (#109)

### Fixed

- A link to a superseded record follows the supersedes chain to its live head. `recall --from ... --edge` reaches the head and marks the link `followed`, `pack` includes it, and import no longer reports a false change for a link that names an old version. `status` already did this. (#108)

## [0.0.12] - 2026-11-30

After updating, run `ktb update` once more inside each repo, or `ktb init` there; the `ktb-migrate` skill changed. Check `ktb --version` before an import that writes. A second, older `ktb` earlier on `PATH` (an old `cargo install`, say) runs instead of the one you pinned.

### Added

- A `changed` item in `ktb import`'s reply says what changes in a `changes` object: links added and removed, checks added and removed, tags added and removed, and whether the title or body changed. The text output adds one line under each changed item. (#104)

### Changed

- A writing `ktb import` stops (exit 3) when `.ktesio/installed` names a newer ktb than the one running, so an old binary on `PATH` can't write over records a newer one keeps. `--force` imports anyway. A dry run shows that version as `newer`, with a warning. (#103)

### Docs

- build.ktesio.dev is rebuilt: a new look with light and dark themes, new copy, docs grouped into Start, Concepts, Guides, Reference and Internals with one page per topic, and search across the docs. (#82)

### Fixed

- A bold paragraph in a deferred-work ledger that only introduces a list, such as `**NITS — N1..N6 (...)**` followed by its N1 to N6 items, is no longer imported as an entry of its own; its items still are. (#105)

## [0.0.11] - 2026-11-30

After updating, run `ktb update` once more inside each repo, or `ktb init` there, to refresh its skills; the `ktb-migrate` skill changed. A repo migrated with an earlier ktb can run `ktb import --from bmad --dry-run` again. Records it already holds by hand, done records, and records whose only change would be the source hash now come back `same` or `matched`, not new or changed.

### Changed

- A done intent counts as closed. `ktb check` no longer warns `dropped` about it, under the title rule or the tag rule, and `ktb import` leaves it as it is instead of relabelling it as history. (#97)
- `ktb import` matches a deferred-work entry to a hand-recorded intent that already stands for it: same ledger file, and the entry's bold lead or first line in its title or body. It doesn't import the entry again. `APPLIED` and `not deferred`, set off by a bracket, dash or comma, close an entry. (#98)
- `ktb import` leaves a record `same` when the only difference is the source hash, and `ktb check` gives no `source-changed` for it. (#100)
- An `init --host` run that leaves some of `ktesio.toml`'s hosts out writes the running version into `.ktesio/installed` when those hosts have nothing to change. Otherwise it names the host that is behind. (#96)

### Fixed

- A story number keeps a trailing letter and a third part: 8.1, 8.1a, 8.10, 8.6.1 and 8.61 are all different stories. Each one matches its own file, tracker key and intent exactly, so lettered and three-part stories no longer turn into copies. (#99, #101)

## [0.0.10] - 2026-11-30

After updating, run `ktb update` once more inside each repo, or `ktb init` there, to refresh its skills; the `ktb-migrate` skill changed. A repo migrated with an earlier ktb can run `ktb import --from bmad --dry-run` to see which epics stories it now matches to the intents it already holds.

### Added

- `ktb import` matches an epics-file story to a live intent the repo already holds for it, by the exact story number opening the title (`N.M:`, `Story N.M`, `KEY-N.M:`) or a `ref` to the story. The story is not imported again: its epic depends on that intent, the dry run lists it in `matched`, and the intent is left as written. Anything ambiguous is imported as before. (#90)
- `ktb import --only PATH` (repeatable) imports only the documents under those paths. (#90)
- `ktb check` warns (`cut-checks`) about a live intent that an import before v0.0.5 cut at 20 checks with a `(N more in ...)` line; importing again restores every check. (#94)

### Changed

- `ktb import` brings in a deferred-work entry whose summary marks it given up (`SUPERSEDED`, `MOVED`, `HANDED TO`, `CHARTERED AS`) as history, tagged `status-dropped`, like a dropped story. A re-import retires the open records earlier versions wrote for such entries. (#93)
- `ktb init` covering every host, and `ktb update`'s refresh, write the running version into `.ktesio/installed` when only the version is older. A newer version is left alone. (#91)
- The `ktb-migrate` skill's re-import advice follows the story matching and `--only`. (#90)

### Fixed

- `ktb check`'s given-up warning reads past import's `Deferred: ` prefix, and takes `MOVED`, `HANDED TO` and `CHARTERED AS` in capitals as marks. `NOT PURSUED` counts only where a mark stands: opening or ending the title, after an arrow, or in a bracket of its own. So a title that only mentions it no longer warns. (#92)

## [0.0.9] - 2026-11-30

### Fixed

- `ktb check` warns (`dropped`) about an active intent whose title marks it given up: `NOT PURSUED` anywhere, a capitalised give-up word such as `SUPERSEDED` or `DROPPED` opening or ending the title, or a bracket that holds only a status, such as `(superseded by 9.5)`. Since 0.0.8, import retires such a story when it comes from an epics file, but a hand-written intent for the same story stayed live. Import and `check` now read titles by the same rules. (#88)
- `ktb doctor`'s capability table no longer marks per-task subagents as `yes` on GitHub Copilot and ZCode. `plan` runs tasks inline on those hosts, so both rows are now `partial` and say what happens instead. A test keeps the table in step with how `plan` routes tasks. (#87)
- `ktb check --scope touched|all` appears in the usage in `--help`, the README and the getting-started page. (#87)

## [0.0.8] - 2026-11-30

After updating, run `ktb update` once more inside each repo, or `ktb init` there, to refresh its skills; the `ktb-migrate` skill changed. In a repo migrated with an earlier ktb, run `ktb import --from bmad --dry-run` before importing again. If it would add records that duplicate ones written by hand, retire the copies with one history decision that supersedes them.

### Changed

- `ktb init` with no `--host`, and the repo refresh that `ktb update` runs, leave a `.codex/config.toml` deleted if a commit deleted it. The step is `skipped` with the commit, and `ktb doctor`'s Codex row says the same. `ktb init --host codex` writes it again. `codex exec` needs it to call the ktesio tools. (#81)
- `ktb import` brings in a story that its epics file marks as not pursued (for example `NOT PURSUED`, `DROPPED`, `(superseded by 9.5)`, or a `Status:` or `Resolution:` line) as history, tagged `status-dropped`. Its own mark wins over the tracker, and its epic no longer depends on it. (#83)
- The `ktb-migrate` skill says to run `ktb import --dry-run` after updating ktb in a repo migrated earlier, and how to retire records that duplicate hand-written ones. (#84)

### Fixed

- `ktb import` closes a code fence only on the marker that opened it, as CommonMark does. A `~~~` block holding a backtick line no longer hides everything after it in the file, such as later epics. Documents that use `~~~` fences may be recorded again on the next import. (#85)

## [0.0.7] - 2026-11-29

After updating, run `ktb update` once more inside each repo, or `ktb init` there, to refresh its skills. A repo migrated from BMAD with an earlier ktb can run `ktb import --from bmad --dry-run` to see what this version would add: requirement bullets, epics' stories, bold-led ledger entries.

### Added

- `ktb import` turns each top-level bullet under a PRD requirement, and each dated `Amended` note, into a check of its own, with its line number. NFR sections give checks too. (#73)
- `ktb import` makes each `### Story N.M:` section of an epics file an intent the epic depends on, unless it already has a story file. A story's checks come from its form: one per `**Given**` block, else its bullets, else its paragraphs. Each story takes its status from the tracker. (#75)
- `ktb import` keeps deferred-work entries written as bold-led paragraphs, as well as list entries. (#79)
- `ktb import` names open tracker stories that a merge commit already landed, in `tracker.merged`, and leaves their status to the tracker. (#78)
- `ktb init` and `ktb import --dry-run` warn when the checkout is behind its upstream, as of the last fetch. A writing `ktb import` stops there unless given `--force`. A branch that is also ahead only gets the warning. (#77)
- A paged `recall` or `status --left` reply says so in `total`, `more` and `page` (for example `1-20 of 30, next skip 20`), and `--skip N` gets the next page. (#71)

### Changed

- `ktb plan` refuses an acceptance id that names another intent, and points to `ktb record intent --supersedes ID --state done` for marking older work done. Before, it silently filed the id under the plan's own intent, so the commit claimed the wrong check. (#70)
- `ktb digest` counts 0 tokens for a passing chore task that changed only records, since no model ran for it. Each cost row names how much of it is estimated. (#72)

### Fixed

- A story file matches its tracker key when BMAD cut the key at 64 characters or spelled the slug differently. (#74)
- `ktb import --cleanup` removes OpenCode's `.opencode/commands/bmad-*` files and a `_bmad/custom/` folder that holds only BMAD's template. Its `references` say when a mention is only a comment. (#76)

## [0.0.6] - 2026-11-29

After updating, run `ktb update` once more inside each repo, or `ktb init` there, to refresh its skills and agents; the `ktb-build` skill and the tier agents changed. A session that started before the update keeps its old `ktb mcp` until it restarts, and `status` now says so.

### Added

- `ktb verify TASK --commit --message TEXT` (`-m TEXT`, or `--message -` to read stdin; MCP `message`) commits under your own message. The Ktesio trailers are still added. (#52)
- `ktb plan --close SLICE` (MCP `plan` with `close: true`) drops a slice's unfinished tasks, keeps the done ones and marks it closed. (#49)
- `ktb record intent --supersedes ID --state open|in-progress|on-hold|done` restates an intent with a new status. (#59)
- `ktb check` warns when an imported record's document has changed since the import, and says how to re-import it. `digest` lists the warning with its other drift. (#58)
- `ktb doctor`'s `installed files` row names the files `ktb init` would change. `ktb update --dry-run` lists the files the repo refresh would change in a new `repo.files` field. (#54, #55)
- mise is the documented way to pin a repo's ktb (`"github:Ktesio/build" = "0.0.6"` in `mise.toml`). `ktb update` leaves a mise-installed ktb to mise and says how to move the pin. (#60)
- `verify`'s reply has a `left_out` field listing the changes it kept out of a task's commit. (#62)

### Changed

- `verify --commit` on a planned task commits only that task's work: the changes under its `files`, any path already staged, and the records its slice wrote. Everything else, tracked or new, stays out and is listed in `left_out`; `git add` a file to include it. Tasks running side by side, or two sessions in one checkout, no longer commit each other's work. A task with no `files`, free-text verify and merges commit as before. (#62)
- Commit subjects end on a whole phrase. When the goal doesn't fit, all of it opens the body. A follow-up commit on a done task says it is a follow-up fix and names the files it changed. (#51)
- `status` reads an intent's own `status-done`, `status-on-hold` and `status-in-progress` tags. `next` passes over done and held work, and `left` lists held intents. Import maps hold, blocked, paused and parked to `status-on-hold`. (#59)
- `verify` ends a slice with its last task. `status` no longer offers to resume a slice whose work is done, or tasks copied by a re-plan from ktb 0.0.4 or earlier. (#49)
- `ktb init --host` for some of the repo's hosts leaves the other hosts' old `kb-*` files in place. A run that covers every host in `ktesio.toml` removes them. (#50)
- At a terminal, `ktb init` asks about user-level tier profiles only when one would change. (#65)
- A record that supersedes others keeps their `source`, `ref` and `paths` unless given new ones; `--fresh` writes only what was given. (#56)
- `ktb import` records each document under its real path, symlinks resolved. After `--cleanup` it still finds the folders its records came from. (#57)
- A `ktb mcp` server older than the repo's skills says to restart the session. (#53)

### Fixed

- Host folders follow `COPILOT_HOME`, `ZCODE_HOME`, `CODEX_HOME` and `CLAUDE_CONFIG_DIR` everywhere. `init` finds a host from its variable alone, and `run` uses the Codex tier profiles in `CODEX_HOME`. (#63)
- `ktb digest --since 0`, or any early date, keeps every built commit. (#64)
- Two `ktb` processes starting on a new cache no longer fail with "database is locked". (#66)
- On Linux, closing the terminal right after a command no longer kills the background update check before it records the latest version. (#61)
- A dry run's terminal screen shows each planned tier without a fail mark. (#67)

## [0.0.5] - 2026-11-29

After updating, run `ktb update` once more inside each repo, or `ktb init` there: either one refreshes the repo's skills and agents and writes its `.ktesio/installed` stamp. Commit the stamp with them.

### Added

- `ktb update` also refreshes the repo it runs in. After it installs a new version, it runs the new binary's `init` for the hosts in `ktesio.toml` and reports what changed as `repo` in its reply. It does the same when `ktb` is already the latest and the repo is behind. User-level files still need `ktb init --yes`, and under `sudo` it leaves the repo alone. (#42)
- A repo whose skills and agents are behind says so. `ktb init` records what it installed in `.ktesio/installed` (the version and a hash of the packaged skills, agents and rules). When that doesn't match the running `ktb`, `status` carries a `skills` note with the command to run, `ktb doctor` shows an `installed files` row, and at a terminal other commands print one line on stderr. Piped output and `ktb mcp` are unchanged. (#42)
- `[verify] env` sets variables for every verify command, `detach = false` runs them in `ktb`'s process group with the terminal as stdin, and `detect = false` runs no detected commands. (#38)
- Plan tasks take an `id`, and `depends` and `triage[].task` take a position or an id. `amend: true` with `slice` changes only the tasks given. (#38)
- A plan task takes `match`, literal text the files to change contain, so a sweep over folders is sized by the files that hold it. (#40)
- `plan` reads each check when the plan is written. It refuses one that doesn't parse or that runs a script from outside the repo, and warns in a new `warn` field about an empty option value, an unset variable or a command that isn't on `PATH`. (#41)
- `ktb import` keeps every check of a long PRD, splitting it into part intents past 6 KB, and reads `### FR-n` headings and `AC<n>` numbers. A dry run lists, as `references`, the tracked files that still mention each path cleanup removes. (#39)
- `ktb check` warns about an active record whose status says it was dropped. (#39)

### Changed

- `ktb init` with no `--host` covers the hosts already in `ktesio.toml` as well as the ones it detects. It stops when the repo's skills were written by a newer `ktb`, so teammates on different versions don't overwrite each other's files, and it never writes through a symlink that leads out of the repo. (#42)
- `verify --commit` stages tracked changes plus the untracked files that are the task's: created since the slice was planned, or named in its `files`. The rest stay out and are named in `flags`. Free-text verify with untracked files in the tree stops and lists them; `git add` what belongs, then pass `--tracked`. (#38)
- A re-plan keeps each task's id, and a done task stays done. (#38)
- A failed check's output keeps its failure lines wherever they are, and what is cut is saved to `.ktesio/cache/logs/<task>.log`. (#38)
- A task is sized by the files it touches: a folder or glob without `match` goes to triage instead of counting every file in it, dependents are distinct modules outside the touched files, and a `docs` task scores no blast radius. (#40)
- An imported document whose status says superseded, cancelled or rejected arrives as history, so recall, packs and `status` leave it out. (#39)
- `ktb import --cleanup` removes the BMAD or SpecKit rules block from `AGENTS.md` and `CLAUDE.md` and rewrites the Ktesio Build block, and a session that started under the old block is told in its next tool reply. (#39)

### Fixed

- A required question (the copy rule, or a `[guard] always_ask` tag) is always on the plan's question card, and the card names the questions it left out. A reason is no longer printed twice. (#40)
- The "user-facing files changed" flag reads the change: an edit that only touches comments, trailing spaces or blank lines no longer raises the `ux` and `copy` lenses. (#41)
- Changes only under `.ktesio/` run none of the repo's commands, and `verify --commit` on a done task commits them without counting an attempt. (#38)
- A verify command that leaves a child holding its output open no longer holds verify up. (#38)
- `ktb verify` fails a task that removed the Ktesio Build block from `AGENTS.md`. (#39)
- Text recall no longer answers with a superseded record. (#39)

## [0.0.4] - 2026-11-29

### Changed

- Skills and agents are named after the command: `ktb-build`, `ktb-shape`, `ktb-sync`, `ktb-check`, `ktb-digest`, `ktb-help`, `ktb-learn`, `ktb-migrate`, and the tier agents `ktb-fast`, `ktb-balanced`, `ktb-deep`, `ktb-triage` and `ktb-review`. Codex profiles are `~/.codex/ktb-<tier>.config.toml` (`codex exec --profile ktb-fast`). Run `ktb init` in each repo after updating: it removes the `kb-*` skills, links, agents and Codex profiles it wrote before (Codex profiles with `--yes`), keeping any files you added, and `ktb doctor` lists what is left as `old names`. (#36)

## [0.0.3] - 2026-11-29

### Added

- When a goal run (`ktb run --intent`) reaches its cap mid-session, it asks whether to `keep` the session going, `pause` it to inspect the tree (then `continue`, `redo` or `kill`), or `kill` it, stashing its uncommitted work. Answer with `ktb run --answer WORD [RUN]` or in the run's terminal; `ktb status` puts the question first in `next`. No answer within `[run] cap_wait_s` (default 1800) pauses it. (#33)
- `ktb run --intent G --reset-spend` stops counting earlier runs of the goal against its cap. (#31)
- A goal run's reply lists the stashes that stopped tasks left. (#32)
- `ktb <command> --help` prints that command's help instead of the global help. (#32)

### Fixed

- Unattended sessions can't change the machine: Claude and Copilot sessions are denied `sudo`, system package managers, global installs and global toolchain changes, and every host is told to stop and name a missing tool. (#29)
- `ktb init` in a clone nested inside another repo writes to the clone: the repo root is the first folder holding `.git`. (#29)
- A goal's shaping session only shapes, and `ktb plan` refuses tasks for a goal with unfinished parts and names the next part, so commits name the part. (#29)
- A goal run passes over a blocked part and still builds the parts that don't depend on it, then lists each blocked part with its session's last line. The cap counts every run of the goal, so a rerun can't start it over. (#31)
- Verify stops paying for attempts that can't pass: a check that fails because a tool isn't installed, or because it needs a clean tree, answers `stop` with the reason instead of retrying and escalating. (#30, #31)
- Acceptance ids are stored bare whatever form `plan` gets, and ids the intent doesn't list are refused, so verify no longer asks for `int-x#int-x#ac1`. (#30)
- pytest is detected only when the repo configures it or a test imports it, not from a `tests/` folder next to `pyproject.toml`. (#30)
- `docs` and `chore` tasks no longer need an acceptance test; their commit's `Ktesio-Checks:` trailer counts as cited. (#30)
- Markers and skipped tests are counted in code only, not in docs, changelogs or READMEs, and `Iterator::skip` no longer counts as a skipped test. (#32)
- A failed check that printed nothing, or a host run with no reply, is stored with a reason. (#32)
- Commit subjects are cut at a word, and a subject that repeats a recent one names the task's first file. (#32)
- `ktb check` no longer reports decisions that extend each other through `depends_on` as contradictions. (#32)

### Changed

- `ktb status` greps only the files changed since the last status, using a per-file cache in `.ktesio/cache/scan`, so it stays fast on large trees. (#32, #34)

## [0.0.2] - 2026-11-28

### Added

- `ktb update` installs the latest version the way `ktb` was installed: Homebrew, cargo or the release binary, checked against `SHA256SUMS`. `--dry-run` says what it would run. At a terminal, `ktb` says once a day when a new version is out; agent runs, CI and `ktb mcp` never check, and `KTESIO_NO_UPDATE_CHECK=1` turns it off. (#21)
- One-line install scripts: `curl -fsSL https://build.ktesio.dev/install.sh | sh` on macOS and Linux, `irm https://build.ktesio.dev/install.ps1 | iex` on Windows. (#20)
- [install.md](https://build.ktesio.dev/install.md), a guide a coding agent follows to install `ktb`, run `ktb init` and check it with `ktb doctor`. (#22)
- `status` always returns `next`: one action, its command and why. `ktb status --left` (MCP: `status {left: true}`) lists what's left. Both come from committed records and git, so every clone gets the same answer. (#24)
- `ktb run --intent GOAL --max-usd N` (or `--max-tokens N`) works through a goal's unfinished intents unattended, one fresh host session each, and stops at a hard spend cap. New `[run]` keys: `max_usd`, `max_tokens`, `goal_tier` and `session_s`. A custom runner reports usage with a `ktesio-usage: TOKENS [USD]` line. (#25)
- `scripts/bench-recall.py` measures retrieval quality of `recall` and `pack`, with floors checked in CI. (#23)
- The docs site, [build.ktesio.dev](https://build.ktesio.dev). (#18)

### Fixed

- `ktb import` reads BMAD from the folders its config names and keeps acceptance checks, build status, ADRs, change proposals and deferred work. SpecKit import reads the current template and the status in `tasks.md`. In a repo with both, `ktb import` without `--from` exits 2 and names each. (#26)
- The MCP `record` tool schema lists `ref`, `source`, `check` and `severity`, so a host can write a control through MCP. (#19)

### Changed

- The records page documents every front matter rule and link type, and a test keeps it in step with the code. (#19)

## [0.0.1] - 2026-11-27

First release on crates.io: `cargo install ktesio-build` installs `ktb`, a CLI and an MCP server with the same commands, for Claude Code, Codex, GitHub Copilot CLI and ZCode. It covers project memory in `.ktesio/`, context packs, routing across fast, balanced and deep tiers, verification with commit trailers, and `ktb import` from BMAD and SpecKit.

[0.0.44]: https://github.com/Ktesio/build/releases/tag/v0.0.44
[0.0.43]: https://github.com/Ktesio/build/releases/tag/v0.0.43
[0.0.42]: https://github.com/Ktesio/build/releases/tag/v0.0.42
[0.0.41]: https://github.com/Ktesio/build/releases/tag/v0.0.41
[0.0.40]: https://github.com/Ktesio/build/releases/tag/v0.0.40
[0.0.39]: https://github.com/Ktesio/build/releases/tag/v0.0.39
[0.0.38]: https://github.com/Ktesio/build/releases/tag/v0.0.38
[0.0.37]: https://github.com/Ktesio/build/releases/tag/v0.0.37
[0.0.36]: https://github.com/Ktesio/build/releases/tag/v0.0.36
[0.0.35]: https://github.com/Ktesio/build/releases/tag/v0.0.35
[0.0.34]: https://github.com/Ktesio/build/releases/tag/v0.0.34
[0.0.33]: https://github.com/Ktesio/build/releases/tag/v0.0.33
[0.0.32]: https://github.com/Ktesio/build/releases/tag/v0.0.32
[0.0.31]: https://github.com/Ktesio/build/releases/tag/v0.0.31
[0.0.30]: https://github.com/Ktesio/build/releases/tag/v0.0.30
[0.0.29]: https://github.com/Ktesio/build/releases/tag/v0.0.29
[0.0.28]: https://github.com/Ktesio/build/releases/tag/v0.0.28
[0.0.27]: https://github.com/Ktesio/build/releases/tag/v0.0.27
[0.0.26]: https://github.com/Ktesio/build/releases/tag/v0.0.26
[0.0.25]: https://github.com/Ktesio/build/releases/tag/v0.0.25
[0.0.24]: https://github.com/Ktesio/build/releases/tag/v0.0.24
[0.0.23]: https://github.com/Ktesio/build/releases/tag/v0.0.23
[0.0.22]: https://github.com/Ktesio/build/releases/tag/v0.0.22
[0.0.21]: https://github.com/Ktesio/build/releases/tag/v0.0.21
[0.0.20]: https://github.com/Ktesio/build/releases/tag/v0.0.20
[0.0.19]: https://github.com/Ktesio/build/releases/tag/v0.0.19
[0.0.18]: https://github.com/Ktesio/build/releases/tag/v0.0.18
[0.0.17]: https://github.com/Ktesio/build/releases/tag/v0.0.17
[0.0.16]: https://github.com/Ktesio/build/releases/tag/v0.0.16
[0.0.15]: https://github.com/Ktesio/build/releases/tag/v0.0.15
[0.0.14]: https://github.com/Ktesio/build/releases/tag/v0.0.14
[0.0.13]: https://github.com/Ktesio/build/releases/tag/v0.0.13
[0.0.12]: https://github.com/Ktesio/build/releases/tag/v0.0.12
[0.0.11]: https://github.com/Ktesio/build/releases/tag/v0.0.11
[0.0.10]: https://github.com/Ktesio/build/releases/tag/v0.0.10
[0.0.9]: https://github.com/Ktesio/build/releases/tag/v0.0.9
[0.0.8]: https://github.com/Ktesio/build/releases/tag/v0.0.8
[0.0.7]: https://github.com/Ktesio/build/releases/tag/v0.0.7
[0.0.6]: https://github.com/Ktesio/build/releases/tag/v0.0.6
[0.0.5]: https://github.com/Ktesio/build/releases/tag/v0.0.5
[0.0.4]: https://github.com/Ktesio/build/releases/tag/v0.0.4
[0.0.3]: https://github.com/Ktesio/build/releases/tag/v0.0.3
[0.0.2]: https://github.com/Ktesio/build/releases/tag/v0.0.2
[0.0.1]: https://crates.io/crates/ktesio-build/0.0.1
