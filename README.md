# Ktesio Build

**The second feature should cost less than the first.**

[![CI](https://github.com/Ktesio/build/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Ktesio/build/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/ktesio-build.svg)](https://crates.io/crates/ktesio-build)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Ktesio Build gives the coding agent you already use a memory, a budget and a definition of done. It isn't another agent: Claude Code, Codex, GitHub Copilot CLI, ZCode, OpenCode, Cursor, Gemini CLI, Antigravity, Windsurf, Cline / Roo Code or Aider still does the work. `ktb` decides what each task needs to know, which model runs it, and when it's finished.

```text
Two chained features · 177k-line Rust workspace · scored by hidden tests

feature 1   3 tasks on the balanced tier, 2 retried                  $4.00
feature 2   feature 1's decision reused, main task passed first try  $1.53
──────────────────────────────────────────────────────────────────────────
both        passed 2/2                                               $5.53
```

One run, on 27 November 2026. The same two features cost $5.93 with plain Claude Code, $13.81 with SpecKit and $17.94 with BMAD. On small one-off repos a plain agent is cheaper: see [Benchmarks](#benchmarks).

## What changes

| On its own, an agent | With Ktesio Build |
| --- | --- |
| **forgets.** Last week's decision ended with the session. | Decisions, intents and assumptions are small files in `.ktesio/`, reviewed in your pull requests. The planner follows a recorded decision without being told to. |
| **overspends.** Every task runs on the model you left selected. | Each task gets one of three tiers (fast, balanced, deep) from its size and risk, then from what has passed first try in this repo. Set `"risk": true` on a [planned task](https://build.ktesio.dev/docs/planning/) to request triage and at least balanced, even for new files. |
| **reads too much.** It greps its way to the files that matter and pays for every line. | Each task gets a context pack: the records and code it needs, cut to a token budget. Building one costs no model tokens. |
| **says "done".** Done means it stopped typing. | Done means the task's check, your tests and your rules passed. Then the task gets one commit, traced to the intent it serves. |

## How a change runs

If `ktb record` reports whitespace that would fail `git diff --check`, fix the named body line and resubmit. The check runs before the record is saved.

When you amend task files, `plan` updates untouched generated assumption drafts. Review any scope warnings before verification.

When [replacing a record](https://build.ktesio.dev/docs/records/#superseding), explain the current rule in words people still search for. Check that the answer covers any exceptions.

Tests can keep citing the original intent ID through any number of status changes. If you rewrite the intent's body, [cite its new ID](https://build.ktesio.dev/docs/records/#body) in the tests that cover it.

Use `ktb workflow inspect TASK --json` to see which questions block the task and why. A matching path, an intent link or a global question can put work on hold.

Start with [controlled workflows](https://build.ktesio.dev/docs/workflow/) for a new project, an existing checkout, a pivot, engineering, design or copy. Choose GitHub Issues, Linear, Fibery, Azure DevOps or none with `ktb tracker choose`. This puts execution behind an operator-provided runner. Configure it before switching an existing project. Read [work item recovery](https://build.ktesio.dev/docs/work-items/) for the queue and provider guides. After a lost verification reply use `ktb verify TASK --status` before retrying.

For work spanning tasks and linked worktrees, select the original intent with `ktb workflow focus INTENT`. Before another attempt, use `ktb workflow progress TASK` for evidence, stalls and cost estimates. After two misses, two prerequisites or 90 minutes without proof, a focused outcome pauses new work for review. Controlled actions need a fresh grant. In an approved direct checkout, use `ktb workflow review` for one action. Record external attempts or advancing proof with `ktb workflow observe`. Use `ktb workflow usage` to price measured model use at current API rates. Compare receipts with `ktb workflow attempts TASK`. Check a live grant with `ktb workflow readiness TASK ACTION TARGET`. [The workflow guide](https://build.ktesio.dev/docs/workflow/) explains operator inputs and the approval changes. To rerun all repository lanes on code changes without cached passes, set `KTESIO_RECHECK_ALL=1`.

Review changed links and their targets in `ktb workflow inspect TASK --json` under `path_reviews`. Execution stays blocked until the operator reconciles them.

You start a change from your agent with the `ktb-build` skill and say what you want. The skill walks four steps: plan, guard, run, settle.

1. **Plan.** It asks `ktb pack` for the context the change needs, splits the change into small tasks with a check each, and sends them to `ktb plan`, which picks a model tier per task.
2. **Guard.** A choice that is costly to get wrong goes on one card, grouped by topic with remaining counts, asked with the host's question tool or shown as text. Your answer is recorded as a decision, so the next change doesn't ask again. Cheap choices are recorded as assumptions.
3. **Run.** Each task runs on its tier. `ktb verify` runs the task's check and the repo's tests. If a coverage floor applies, the command must succeed and its last percentage must be valid and meet the floor. Once the checks pass, `ktb verify` makes one commit per task with trailers such as `Ktesio-Task:` and `Ktesio-Intent:`.
4. **Settle.** You get a digest: the commits made, the assumptions waiting for you and the tokens spent by tier. `ktb accept` turns an assumption into a decision; `ktb reject` lists the commits built on it.

For an intent with an open plan, `ktb status --left` marks uncommitted citations and names the task being verified. A failed check leaves the work visible. A stopped verification requires [operator review](https://build.ktesio.dev/docs/verification-recovery/#when-an-attempt-stops) before repair.

Run [`ktb status --left --worktrees`](https://build.ktesio.dev/docs/status/#evidence-in-sibling-worktrees) to find missing checks cited on other local worktree branches. Unmerged work stays out of this branch’s counts.

If you rewrite an intent, `ktb pack` and `ktb run` refuse tasks planned for the old requirements. Close the old slice with `ktb plan --close <slice>` and plan the new intent. Changing only the status keeps the plan usable.

[How it works](https://build.ktesio.dev/docs/how-it-works/) covers each step.

For a code task, cite each acceptance check in a test or script with an ID such as `<intent-id>#ac1`. The task check can generate these references. Missing IDs fail before repository commands run. Both `verify` and `status` ignore citations under `.ktesio/`, `.agents/`, `.claude/` and `.codex/`. [Verification and review](https://build.ktesio.dev/docs/verification/) explains when to stage a test.

## Install

```sh
curl -fsSL https://build.ktesio.dev/install.sh | sh    # macOS and Linux
irm https://build.ktesio.dev/install.ps1 | iex         # Windows PowerShell
```

If `ktb` on your PATH is a shim or a mise pin, the scripts stop before downloading anything. Update it with your version manager. For mise, change the pin in `mise.toml` and run `mise install`.

Otherwise the script reuses the existing install method. For a fresh install it tries Homebrew if you have `brew`, then the prebuilt binary from GitHub Releases, checked against the release's `SHA256SUMS` and installed without sudo. With `gh` on your PATH, the script also verifies the archive’s build provenance. Set `KTB_REQUIRE_PROVENANCE=1` to require that check. Where no binary fits, it builds from crates.io with cargo. [Getting started](https://build.ktesio.dev/docs/getting-started/#install) has the options.

Or tell your coding agent:

```text
Install Ktesio Build from https://build.ktesio.dev/install.md
```

Or install by hand:

```sh
brew install ktesio/tap/ktb     # macOS and Linux
cargo install ktesio-build      # from crates.io, builds from source
```

Prebuilt binaries cover Linux (x86_64, arm64; glibc 2.35+), macOS (arm64, x86_64) and Windows (x86_64). Building from source needs Rust 1.90 or newer (`rustup update`). To build this checkout, run `cargo install --path crates/ktesio-cli`.

Release archives carry build provenance attestations, checked with `gh attestation verify <file> --repo Ktesio/build --signer-workflow Ktesio/build/.github/workflows/release.yml --source-ref refs/heads/main`. [Verify a download](https://build.ktesio.dev/docs/getting-started/#verify-a-download) covers mise, Homebrew and cargo.

`ktb update` upgrades a release binary, Cargo or Homebrew install. If your version was withdrawn, binary and Cargo installs can also [roll back](https://build.ktesio.dev/docs/getting-started/#updating). To hold a repo at one version, [pin it with mise](https://build.ktesio.dev/docs/getting-started/#pinning-a-version-for-a-repo).

## Set up a repo

```sh
cd your-repo
ktb init      # detects your hosts; writes ktesio.toml, skills, agents, MCP entries and the AGENTS.md rules
ktb doctor    # what each host can do here, and the fallback when it can't
```

Review and commit the files `init` writes in the repo. Codex tier profiles and the Antigravity and Windsurf MCP settings live in your home directory. Preview changes with `ktb init --dry-run` before using `--yes` for user-level files. Restart your agent session to pick up the changes. Running `init` again rewrites only files whose content changed. Both `ktb init` and `ktb update --init` keep your MCP permissions when they repair the server command. `init` also fetches the embedding model once per machine; if it can't, `ktb sync` does later. [Hosts](https://build.ktesio.dev/docs/hosts/#what-init-writes) lists every file.

**Codex approvals.** In a trusted project, a new `ktesio` MCP entry automatically approves every Ktesio Build tool in both interactive sessions and `codex exec`. Without another prompt, `verify` can run check commands and commit changes, and `digest` can revert commits. To block both tools, add `disabled_tools = ["verify", "digest"]` under `[mcp_servers.ktesio]` in `.codex/config.toml`. [Codex tool approvals](https://build.ktesio.dev/docs/hosts/#codex-tool-approvals) covers the other tools and what a refresh keeps.

You then drive Ktesio Build from your agent, through ten skills. In Claude Code a skill is `/name`. In Codex it is `$name`.

| Skill | Use it to |
| --- | --- |
| `ktb-workflow` | choose work items, scope, evidence, budget and permissions |
| `ktb-build` | build any unit of work: plan it into tasks, run each on its tier, verify and commit |
| `ktb-shape` | turn a new product or big feature into intents with acceptance checks |
| `ktb-digest` | see what was built, which assumptions to settle, and cost by tier |
| `ktb-check` | find records that drifted from the code. In a terminal, `ktb check` groups repeated stale warnings by first changed file. Add `--json` for individual findings |
| `ktb-sync` | refresh the index after edits, a pull or a branch switch |
| `ktb-migrate` | import an existing BMAD or SpecKit repo |
| `ktb-learn` | turn repeated procedures into skills |
| `ktb-pivot` | change direction mid-build: supersede, close or re-plan, revert only what you name |
| `ktb-help` | ask what to run next |

`ktb import --dry-run --only PATH` previews a migration under one file or folder. It flags stale records by their full repo-relative source path, so files with the same name in other folders stay separate.

## Hosts

One setup in the repo serves all eleven hosts. They differ in what they let Ktesio Build do:

| Host | A model per task | Usage it reports |
| --- | --- | --- |
| Claude Code | Yes: each tier agent names its model and effort | Tokens and USD, from headless runs |
| Codex | In headless runs, through a matching tier profile or explicit flags. A live session keeps one model, so routing is advice there | Tokens |
| GitHub Copilot CLI | In headless runs, per tier. A live session keeps one model, so routing is advice there | Tokens. Copilot bills premium requests, not USD |
| ZCode | Its tier agents name a model, but a live session runs tasks inline on its own model. A headless run uses one model | Tokens, when ZCode reports them |
| OpenCode | Its tier agents name a model, but a live session keeps its own. Headless runs pass the tier's model per task when a tier sets one | Tokens and USD, from headless runs |
| Gemini CLI | In headless runs (`gemini -p --model`). A live session keeps one model | Tokens and cost when reported in `stream-json` |
| Aider | In headless runs (`aider --model`). Uses CLI commands directly | Tokens and USD, from headless output |
| Cursor, Antigravity, Windsurf, Cline / Roo Code | Live session chooses model in the editor; headless via `[run] cmd` | Estimated from packs live, or `ktesio-usage:` from `[run] cmd` |

`ktb doctor` can exit 0 even when a host needs setup. Check `ready` and the rows for the host you use. T3 Code drives Claude Code or Codex underneath, so a repo set up for those works in T3 Code as is. [Hosts](https://build.ktesio.dev/docs/hosts/) has the files each host reads and the fallback for each gap.

When many decisions cover the same change, run [`ktb check --all --review`](https://build.ktesio.dev/docs/records/#review-shared-changes) and choose which decisions still hold. Each selected ID gets its own confirmation.

`ktb check` reports [record paths that no longer match](https://build.ktesio.dev/docs/records/#drift). Globs such as `docs/**/*.md` and `assets/*.png` count tracked files still on disk even when the code index skips them.

## Commands

`ktb` is one binary: a CLI with twenty-one commands and an MCP server. Nine of the commands are also MCP tools with the same name and the same JSON.

| To | Commands |
| --- | --- |
| set up and update | `init`, `doctor`, `update` |
| read and write the project memory | `status`, `recall`, `record`, `check` |
| build context | `sync`, `pack` |
| build a change | `plan`, `verify`, `run` |
| settle and report | `digest`, `accept`, `reject`, `report` |
| explore progress in the terminal or export an HTML dashboard | [`ui`](https://build.ktesio.dev/docs/cli/#ui) |
| sync intent status with GitHub Issues | [`tracker`](https://build.ktesio.dev/docs/cli/#tracker) |
| share what routing learned with teammates | `share` |
| move over from BMAD or SpecKit | `import` |
| serve the tools to a host | `mcp` |

A `check` task that changes nothing needs at least one passing check. It can finish without a commit. See [Verification](https://build.ktesio.dev/docs/verification/).

In [`ktb digest`](https://build.ktesio.dev/docs/status/), failed npm checks are grouped by their diagnostic within each task kind and tier. A successful retry keeps the original failure in the report.

The MCP tools are `status`, `recall`, `record`, `sync`, `pack`, `plan`, `verify`, `check` and `digest`.

When `ktb verify` requests [UX and copy review](https://build.ktesio.dev/docs/verification/#review-lenses), `review.copy_triggers` in JSON lists the paths and reasons. A file extension can prompt review even when the visible label stays the same.

If Git can't confirm a stash for a stopped task or session, [`ktb run`](https://build.ktesio.dev/docs/run/#when-an-attempt-goes-wrong) stops the whole run. Check `git status` and `git stash list` before you resume. A confirmed save includes the SHA to use with `git stash apply <sha>`.

`ktb help` prints every command, and `ktb <command> --help` prints that command's lines. Output is one short screen on a terminal, and JSON when stdout isn't a terminal or with `--json`. Exit codes: 0 ok, 1 a check failed, 2 usage error, 3 environment problem (run `ktb doctor`), 128 plus the signal when Ctrl-C, SIGTERM or SIGHUP stopped a running check or `ktb run`. [CLI](https://build.ktesio.dev/docs/cli/) lists every flag.

`ktb run SLICE --dry-run` previews a slice without changing its run state or your working tree. Use [`ktb run SLICE --parallel`](https://build.ktesio.dev/docs/run/) to run independent tasks in separate Git worktrees. With a focus, tasks run one at a time so each result can pause the next launch. Check the last receipt with `ktb verify TASK --status` before retrying a stopped task with `ktb run SLICE`. If it passes, its dependents can run in the same invocation.

## Its own cost

A tool that sits in every session has to be cheap to keep there. CI fails a change that breaks one of these limits:

| What | Limit | Measured |
| --- | --- | --- |
| Cold start: `ktb status`, median of 50 runs | under 20 ms | 3.5 ms |
| CPU time of `ktb status` on 400 records, median of 50 runs | under 30 ms, 80 ms on macOS | 5 to 12 ms on CI, 28 ms on macOS |
| Size of the `ktb` binary | under 28 MB on Linux | 25.3 MB |
| A context pack on a 100k-line repo | under 1 s | 34 ms |
| All nine MCP tool schemas together | under 1,500 tokens | |
| Each skill or agent file | under 1,200 tokens | |
| Line coverage of the workspace | at least 90% | 96% |

`ktb pack` counts the complete Markdown, including headings, against the [tier budget](https://build.ktesio.dev/docs/context/#tier-budgets). If even the task summary and applicable controls cannot fit, it reports the minimum budget you need.

[Trace record rankings](https://build.ktesio.dev/docs/search/#diagnosing-changes-in-live-recall) to see why an answer moved. CI compares retrieval changes against the base binary on the same records and keeps the pinned quality floors for every PR.

The 400-record `status` figures are CPU time: hosted CI runners print 5 to 12 ms, and the median of 13 runs on 13 December 2026, a release build on an Apple silicon Mac under load, was 28 ms. The same work costs three to five times the CPU on macOS, so the limit there is 80 ms. CI also prints, with no limit, the CPU time of `ktb recall <id>` on the same records (15 ms on macOS).

It also prints, with no limit yet, the CPU time of a `ktb sync` with nothing to do in the 100k-line repo with the same 400 records (17 ms, median of 9 runs), and how long eight `ktb recall --text` calls started at once take until the last answers (69 ms, against 35 ms for one call alone in the same run), the median of three runs of `BENCH_PACK_RUNS=9 scripts/bench-pack.py` on 13 December 2026 on the same Mac.

Measured figures are one run each: cold start and pack on 29 November 2026, on the v0.0.6 release build on an Apple silicon Mac; coverage from the CI job. There is no async runtime and no vector database, and search makes no network call. [Development](https://build.ktesio.dev/docs/development/) has every limit and the script that holds it.

## Benchmarks

[Mixed record evaluation](https://build.ktesio.dev/docs/search/#mixed-record-evaluation) compares decisions, intents, contracts and lessons on separate development and final questions. The human-reviewed score is reported separately from the original recall benchmark.

Each flow builds the same features from the same prompt in a fresh copy of the repo. A run passes only on acceptance tests the agent never sees. Cost is what Claude Code reports.

Two chained features in a 177k-line Rust workspace:

| Flow | Hidden tests | Cost |
| --- | --- | --- |
| Ktesio Build | 2/2 | $5.53 |
| plain Claude Code | 2/2 | $5.93 |
| SpecKit | 2/2 | $13.81 |
| BMAD | 2/2 | $17.94 |

Three small fixtures:

| Flow | Hidden tests | Cost | Wall time |
| --- | --- | --- | --- |
| plain Claude Code | 3/3 | $1.02 | 167 s |
| Ktesio Build | 3/3 | $2.42 | 408 s |
| SpecKit | 3/3 | $4.79 | 970 s |
| BMAD | 3/3 | $5.27 | 960 s |

One sample per flow, so expect run-to-run variance. The Ktesio Build figure on the real repo is its second run. Its first run, in the same round as the other three flows, cost about $7–9, and its first feature hit the 60-minute limit.

- **Use it when** features build on each other in a real codebase. A recorded decision and a router that has seen your repo then have something to work with.
- **Stay with a plain agent when** the repo is small and the work is one-off. There is nothing yet to remember and little to route.

[Benchmarks](https://build.ktesio.dev/docs/benchmarks/) has every run, the method and the caveats.

## Documentation

The docs live at [build.ktesio.dev](https://build.ktesio.dev); their source is in [`docs/`](docs/content/docs/). Leading a team? Start with [For teams](https://build.ktesio.dev/teams/).

| Read | For |
| --- | --- |
| **Start** | |
| [Getting started](https://build.ktesio.dev/docs/getting-started/) | install, set up a repo, the skills, a first build, updating and pinning |
| [How it works](https://build.ktesio.dev/docs/how-it-works/) | the four steps: plan, guard, run, settle |
| **Concepts** | |
| [Records](https://build.ktesio.dev/docs/records/) | the `.ktesio/` format: record kinds, fields, links and tags |
| [Context packs](https://build.ktesio.dev/docs/context/) | what `sync` indexes, what a pack contains and how it is cut to a budget |
| [Routing and learning](https://build.ktesio.dev/docs/routing/) | how a task gets its tier and how routing learns from outcomes |
| [Planning and the guard](https://build.ktesio.dev/docs/planning/) | what `plan` takes and returns, re-planning, and which calls ask you |
| [Controlled workflows](https://build.ktesio.dev/docs/workflow/) | choose evidence, scope, approvals and budget |
| [Work item synchronization](https://build.ktesio.dev/docs/work-items/) | connect a tracker and recover from an outage |
| [Recover verification](https://build.ktesio.dev/docs/verification-recovery/) | inspect an interrupted attempt before retrying |
| [Verification and review](https://build.ktesio.dev/docs/verification/) | what `verify` runs, what a commit holds, merges and review lenses |
| **Guides** | |
| [Headless and goal runs](https://build.ktesio.dev/docs/run/) | `ktb run` for a slice or a whole goal, and what happens at the cap |
| [Budgets and cost](https://build.ktesio.dev/docs/budgets/) | token budgets, spend caps, and cost per merged change with `ktb report` |
| [Status, digest and settling](https://build.ktesio.dev/docs/status/) | the next step, what's left, the digest, and settling assumptions |
| [Status rules](https://build.ktesio.dev/docs/statuses/) | your own intent statuses in `[[status]]`: what each one does to next, goal runs and the done count |
| [Work as a team](https://build.ktesio.dev/docs/teams/) | what to commit, reviewing records, one config, one `ktb` version, shared routing |
| [Migrate from BMAD or SpecKit](https://build.ktesio.dev/docs/migrate/) | what `ktb import` reads, what maps to what, and cleanup |
| **Reference** | |
| [CLI](https://build.ktesio.dev/docs/cli/) | every command, flag and exit code |
| [Configuration](https://build.ktesio.dev/docs/configuration/) | every `ktesio.toml` table and key, and the environment variables |
| [For agents](https://build.ktesio.dev/docs/agents/) | the MCP tools, their JSON, and the plan input |
| [Hosts](https://build.ktesio.dev/docs/hosts/) | the eleven hosts, what `init` writes, and what each host can and can't do |
| **Internals** | |
| [Storage and search](https://build.ktesio.dev/docs/search/) | the SQLite index, the search pipeline and the measurements |
| [Record recall across four releases](https://build.ktesio.dev/docs/recall-results/) | paired model results, missed answers and how to repeat the checks |
| [Development](https://build.ktesio.dev/docs/development/) | crate layout, budgets checked in CI, tests, fixtures and releases |
| [Benchmarks](https://build.ktesio.dev/docs/benchmarks/) | Ktesio Build vs SpecKit vs BMAD vs plain Claude Code, by date and version |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes.

When squashing commits, keep the [trailers](https://build.ktesio.dev/docs/verification/#commit-trailers) together in the final paragraph. Leave a blank line between prose and trailers, even when signing off. `ktb digest` lists commits with a valid `Ktesio-Task:` trailer.

## License

Apache-2.0. See [LICENSE](LICENSE).
