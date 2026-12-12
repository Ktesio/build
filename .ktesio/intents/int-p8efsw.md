+++
id = "int-p8efsw"
kind = "intent"
title = "The docs at 0.0.32 count nine skills, explain ktb-pivot and list each reply field"
created = "2026-12-12"
paths = ["docs/content/docs", "docs/data/facts.toml", "README.md"]
tags = ["docs"]
+++

A reader of build.ktesio.dev at 0.0.32 finds each change of 0.0.30 to 0.0.32 on the page that owns its topic. The feature pull requests wrote most of it; an audit of the site against the code at v0.0.32 found what they left: three places still count eight skills, `ktb-pivot` has one table row and no page says what it walks, and some reply fields and refusals are told on one page only.

ac1: no page, nor the README, counts eight skills: `! grep -rn "eight skills" README.md docs/content docs/data docs/templates`, and `docs/data/facts.toml` lists `ktb-pivot`.
ac2: Planning has a section on changing direction mid-build that names `ktb-pivot`, and Getting started and How it works link to it: `cd docs && zola build` resolves `@/docs/planning.md#change-direction-mid-build`.
ac3: For agents lists `moved` and `slice_intent` in the plan and verify replies, Planning lists the coverage-threshold warning and the refused re-plan of a stranded slice, Status lists `stopped` in `left.slice`, and Budgets and Verification say what `plan --close --revert` and `reject --revert` do and refuse.
ac4: Search says when and why the recall hit@5 floor moved to 86% and then to 84%, with the figures in `scripts/bench-recall.py`.
