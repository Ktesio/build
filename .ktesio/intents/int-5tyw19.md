+++
id = "int-5tyw19"
kind = "intent"
title = "Tasks no model ran for count no tokens, and digest names its estimates per row"
created = "2026-11-29"
+++

`ktb digest` must not put invented numbers in its cost rows. Seen after migrating a BMAD repo: 136 chore tasks that only wrote a line under `.ktesio/` and ran no model were each counted as the fast tier's 8,000-token guess, about 1.1M tokens, and the one "(estimates)" mark on the heading did not say which rows were guesses.

ac1: a passing chore task verified without `tokens` whose change is only under `.ktesio/` counts 0 tokens, not estimated; a task of another kind with the same change keeps the tier estimate.
ac2: `verify` with `tokens: 0` records 0, not estimated.
ac3: other tasks verified without `tokens` keep the tier estimate, marked estimated.
ac4: each `digest` cost row has `estimated_tasks` and `estimated_tokens`, and its human line says how many of its tokens are estimates.
