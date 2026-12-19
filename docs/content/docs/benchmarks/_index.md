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
