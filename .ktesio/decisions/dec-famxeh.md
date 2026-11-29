+++
id = "dec-famxeh"
kind = "decision"
title = "Page-weight ceilings are set from the finished build, about 15% above what it weighs"
created = "2026-11-29"
links = ["depends_on:dec-wsnn7d"]
paths = ["docs/check.sh"]
tags = ["docs"]
subject = "page-weight-ceilings-docs-check-fonts"
+++

`docs/check.sh` holds one ceiling each for the site's fonts, scripts and styles (uncompressed totals in `docs/public/`), set about 15% above what the finished redesign weighs, not picked in advance. The owner chose this on 29 November 2026 over fixed 400 / 40 / 120 KB ceilings. Why: a ceiling close to the real size catches growth; a guessed one either blocks the design or guards nothing. Raising a ceiling later is a deliberate edit to `check.sh` in the PR that needs it.
