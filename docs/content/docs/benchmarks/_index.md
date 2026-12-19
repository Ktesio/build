---
title: "Benchmarks"
description: "Ktesio Build vs SpecKit vs BMAD vs plain Claude Code, by date and version."
weight: 80
sort_by: "date"
template: "docs-section.html"
page_template: "docs-page.html"
---

This page lists every benchmark run of Ktesio Build against SpecKit, BMAD and plain Claude Code, and says how a run is measured. Each run has its own page, named `<date>-<version>-<commit>.md`, so you can compare results across releases. Each flow builds the same features, from the same prompt, in a fresh copy of the repo. Every run is scored by hidden acceptance tests that the agent never sees.

## Runs

| Date | Version | Suite | Flows | Ktesio Build | plain | SpecKit | BMAD |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-11-27 | [0.0.1 `a57d7a6`](@/docs/benchmarks/2026-11-27-0.0.1-a57d7a6.md) | real repo, 2 chained features | Ktesio Build | **2/2, $5.53** | n/a | n/a | n/a |
| 2026-11-27 | [0.0.1 dev](@/docs/benchmarks/2026-11-27-0.0.1-dev.md) | real repo, 2 chained features | all | 2/2*, ~$7–9 | 2/2, $5.93 | 2/2, $13.81 | 2/2, $17.94 |
| 2026-11-27 | [0.0.1 dev](@/docs/benchmarks/2026-11-27-0.0.1-dev.md) | `bench/`, 3 fixtures | all | 3/3, $2.42 | 3/3, $1.02 | 3/3, $4.79 | 3/3, $5.27 |

\* The run was killed at the time limit after its work was committed, and part of its cost was estimated. The run's page has the details.

A flow that didn't run is marked n/a. To compare across flows, read a row against the last row that ran that flow on the same suite.

On the three small `bench/` fixtures, plain Claude Code cost less than every workflow, Ktesio Build included: $1.02 against $2.42. On the real repo, the latest Ktesio Build run cost $5.53, against $5.93 for the last plain run.

## How a run is measured

- **Cost:** what Claude Code reports (`total_cost_usd`). It covers the outer session and every nested headless run, because each flow's `claude` resolves to a counting shim. A call that is killed, or ended after it hangs, is priced from its token stream. A shared ledger enforces a hard cap on each run.
- **Passing:** a run passes only on the hidden tests. The flow's own tests don't count.
- **Real-repo fixtures:** they stay local (`--bench bench-real/`, untracked). Their code is never in this repository, and their pages describe the repo only in general terms.

Caveats:

- **One sample.** Each row is a single run per fixture, so expect run-to-run variance.
- **Mixed builds.** A row that re-runs only Ktesio Build compares against the other flows' last run, which may have used an older Ktesio Build build.

## Offline retrieval and task packs

The [frozen holdout](https://github.com/ktesio/build/blob/main/scripts/bench-holdout.json) has 12 recall questions about decisions, contracts, lessons and intents, plus 12 planned tasks in synthetic Rust and Python repositories. Four tasks have a superseded requirement. The script plans against the current intent and checks whether the old text still appears. It runs no agent and never executes the task commands.

```sh
python3 scripts/bench-holdout.py target/release/ktb
python3 scripts/bench-holdout.py target/release/ktb --model off
```

The first command needs the cached default model. Both commands run offline and stop if `ktb sync` reports a different model. CI runs both after the pinned retrieval benchmark and reports elapsed time and scores without changing its floors.

Add `--json` to compare runs by fixture checksum, question and intent ID. Recall ranks cover the first ten results. For fast, balanced and deep packs, compare file rank, estimated tokens and repeated bytes. A missing rank is `null`. Repeated bytes count each copy after the first of a line with whitespace and acceptance labels normalized. Each pack gets separate checks for the decision text, exclusion, command, current acceptance text and symbol signature. A file hit alone earns none of these.

## Adding a run

```sh
cargo build --release
scripts/bench-compare.py target/release/ktb --flows ktesio,plain,speckit,bmad --budget-usd 20 --out run.json
```

1. The SpecKit flow needs `specify` on PATH. The BMAD flow needs `KC_BMAD_SRC` set to a BMAD 6.12+ `_bmad` folder.
2. `run.json` and the first line of output give the date, the ktb version, the commit (with `-dirty` if the tree had changes) and the Claude Code version.
3. Add `docs/content/docs/benchmarks/<date>-<version>-<commit>.md`, named after them, with `title`, `description` and `date` front matter like the other run pages. Copy the results table from the end of the output, with the versions of the other flows.
4. Add a row at the top of the Runs table.

## Compare balanced context packs

Run the [context harness](https://github.com/Ktesio/build/blob/main/scripts/bench-context.py) with two local binaries.

```sh
python3 scripts/bench-context.py --current /path/to/current/ktb --candidate /path/to/candidate/ktb
```

The default solution host copies reference edits with embeddings off. All six untouched fixtures must fail their hidden checks. The suite adds a two-step stock report, a partially completed import and a fresh checkout with a recorded decision to the three small fixtures. The import resumes from a work-in-progress commit with no prior chat. The harness tests the edits and retained work, not the runner’s stash recovery.

Each condition starts from the same Git snapshot, including eight older decisions touching the task files. Each gets the same request and editable paths. Only the current and candidate conditions append balanced task packs. The harness builds each pack once per binary and fixture. Three repetitions rotate the condition order. The host can edit files but cannot commit. A pass requires successful host completion, complete accounting, edits to every requested file, preserved work markers, no unrelated edits and passing hidden and project tests. The scorer requires the expected number of hidden tests to finish, without skips.

The [experimental patch](https://github.com/Ktesio/build/blob/main/scripts/bench-context/short-paths.patch) targets `49bf4b7e`. In a disposable checkout of that revision, build and save a release binary, apply the patch with `git apply --unidiff-zero`, then build the second binary. Keep the two binaries separate. The experiment ranks path matches by existing search results and shortens weaker matches. It does not change installed defaults.

### Running the host comparison

Use an isolated macOS account with no private files and a cached `minishlab/potion-base-8M` model. The scorer uses the macOS sandbox to run generated Python with scratch writes and no network. Run the command above with `--host claude --preflight` first. It checks both binaries, the model, mandatory decisions, actual reductions and reference solutions without invoking Claude.

For an authorized paid run replace `--preflight` with `--budget-usd 30 --out /absolute/external/trials.jsonl`. Each trial gets one invocation of Claude Haiku 4.5 at the model default effort, a 180-second timeout and a $0.45 host limit. Only Read, Write, Edit, Glob and Grep are enabled. The harness reserves $2 against overruns because the host can report costs after crossing its per-call limit. Keep the ledger and its per-user lock at `~/.local/state/ktb/context-trials.lock`. Resume with the same command and binaries. Missing billing, an unexpected model or a pending row stops further spending.

The JSONL includes failures. The summary gives medians, minima and maxima. Cost per success divides all reported spend by successes and is null without a success or complete accounting. Estimated prompt tokens use four bytes per token. Billed tokens include cache reads and writes. Retries count reported API retries and interventions count permission denials. Elapsed time combines host time and the measured setup time, excluding scoring. Offline solutions only validate the harness. Compare correctness, safety, cost and interventions before considering a default change.
