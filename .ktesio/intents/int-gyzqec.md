+++
id = "int-gyzqec"
kind = "intent"
title = "The home page shows what changes for an engineer, with every number sourced"
created = "2026-11-29"
links = ["implements:dec-kfyjra"]
paths = ["docs/templates/index.html", "docs/content/_index.md", "docs/data/facts.toml", "docs/content/teams.md"]
tags = ["docs", "copy"]
+++

The home page leads with the outcome, walks through one worked example, and covers memory, budget, verification, teams and hosts, the tool's own budgets and the benchmarks, including where it loses. For an engineer deciding whether to try Ktesio Build; team leads get a page of their own.

Out of scope: new benchmarks; claims the repo can't prove.

ac1: the home page's h1 is "The second feature should cost less than the first." and its sections follow the order in `dec-kfyjra`: problem, run, memory, budget, done, team and hosts, its own budgets, benchmarks, start.
ac2: benchmark costs, times and CI ceilings shown on the home page come from `docs/data/facts.toml`; none is typed into a template, and the build fails when a benchmark cost in that file is missing from the benchmark pages.
ac3: with JavaScript off the run figure shows its final state, and every section is readable.
ac4: the page says that on small repos plain Claude Code is cheaper, and marks the benchmark as one sample per flow.
ac5: the page claims nothing `dec-kfyjra` rules out: no multiplier without its source, no prebuilt binaries or Homebrew before the first public release, no pull-request automation.
ac6: `/teams/` exists, is linked from the header, and covers shared records, one committed config, pinning, team routing, spend caps and `ktb report`.
