# Benchmarks: Ktesio vs SpecKit vs BMAD vs plain Claude Code

Run on 2026-11-27, on one macOS laptop, with `scripts/bench-compare.py`. Each flow builds the same features from the same prompt in a fresh copy of the repo. The flow's own tests don't count: every run is scored by hidden acceptance tests that the agent never sees.

## Results

### Small fixtures (`bench/`: a greenfield CLI, a feature in an existing repo, a refactor)

| Flow | Passed | Cost | Wall time |
| --- | --- | --- | --- |
| plain Claude Code | 3/3 | $1.02 | 167 s |
| Ktesio | 3/3 | $2.42 | 408 s |
| SpecKit | 3/3 | $4.79 | 970 s |
| BMAD | 3/3 | $5.27 | 960 s |

On repos this small, Ktesio's planning and verify steps cost more than they save.

### Real repository: two chained features in a 177k-line Rust workspace

The repo is a private, BMAD-native Rust workspace with 103 intents and 11 decisions already recorded. Step 1 extends a query language with new term types. Step 2 builds a check on top of step 1, and its correct behaviour depends on a choice made in step 1.

| Flow | Passed (both steps) | Cost, both steps |
| --- | --- | --- |
| plain Claude Code | 2/2 | $5.93 |
| **Ktesio** | **2/2** | **$5.53** |
| SpecKit | 2/2 | $13.81 |
| BMAD | 2/2 | $17.94 |

What happened in Ktesio's run:

- **Step 1:** $4.00 in 41.5 min. It ran 3 tasks, all on the balanced tier, and 2 of them needed a second attempt.
- **Step 2:** $1.53. Step 1's outcomes taught the router that features in this repo often fail on balanced. So the main task went straight to deep and passed on the first attempt, for $0.50. The docs task ran on fast and passed on the first attempt, for $0.015.
- **Reusing step 1's choice:** Step 2's plan found that choice through recall and attached it to the main task, without the prompt mentioning it. Every flow made the same call on that question.
- **Scope:** SpecKit also edited CI files that the task didn't ask for.

## How it was measured

- **Cost:** Cost is what Claude Code reports (`total_cost_usd`). It covers the outer session and every nested headless run, because each flow's `claude` resolves to a counting shim. A run that was killed is priced from its token stream. A shared ledger enforced a hard cap on each round.
- **Versions:** Claude Code 2.1.327, Ktesio at `a57d7a6` for its second real-repo round, SpecKit 1.4.6.dev0 (`f2010547`), and the BMAD Method plugin 6.13.0-next with installer 6.12.4. Models were whatever each flow chose by default. Ktesio's tiers were Haiku, Sonnet and Opus.

Caveats:

- **One run each.** Each flow ran once per fixture, so expect run-to-run variance.
- **Ktesio's real-repo number is a second round.** In the first round, Ktesio's step 1 was killed by the harness at 60 minutes, though the work it had committed passed. That round also missed some nested calls, and its cost was about $7–9. The fixes that came out of it (scoped tests in verify, one record per title, metering of nested and killed calls) went in before the second round. The other flows were not re-run.
- **The real repo's code is not in this repository.** Its fixtures stay local (`--bench bench-real/`, untracked).

## Reproducing

```
scripts/bench-compare.py target/release/ktesio --flows ktesio,plain,speckit,bmad --budget-usd 20
```

The SpecKit flow needs `specify` on PATH. The BMAD flow needs `KC_BMAD_SRC` set to a BMAD 6.12+ `_bmad` folder. Results stay local unless `--out` names a file.
