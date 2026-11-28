+++
id = "int-f3jana"
kind = "intent"
title = "status --left lists the gaps before a release"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/progress.rs"]
tags = ["status"]
+++

For "what's left before release?": unfinished intents with their missing checks or, in a repo with no intents yet, gap signals from the tree. kb-shape turns the list into intents.
ac1: `status --left` lists unfinished intents in build order with their missing checks, and counts the finished ones.
ac2: with no intents it reports gap signals: TODO-style markers, skipped tests and unchecked Markdown boxes (a count and up to 5 locations each), missing release files (README, LICENSE, CHANGELOG, CI) and a BMAD or SpecKit source.
ac3: with no records, `next` is `ktb import` when a BMAD or SpecKit source exists, else kb-shape on "what's left".
ac4: the left reply fits the reply token budget.
