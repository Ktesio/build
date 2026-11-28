+++
id = "int-f3jana"
kind = "intent"
title = "status --left lists what's left, even in a repo with no records"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/progress.rs"]
tags = ["status"]
+++

For "what's left before release?" a host needs the gaps as evidence, cheaply: unfinished intents with their missing checks, and in a brownfield repo just after `ktb init`, signals read straight from the tree. kb-shape turns that list into intents; nothing is guessed in Rust.
Out of scope: judging release readiness for a specific product type; that is kb-shape's job.
ac1: `ktb status --left` (MCP `status {left: true}`) lists unfinished intents in build order with their missing acceptance checks, and the count of finished ones.
ac2: with no intents it reports tree signals: TODO/FIXME/XXX/HACK and todo!/unimplemented! markers, skipped tests and unchecked Markdown boxes, each with a count and up to 5 locations, release files that are missing (README, LICENSE, CHANGELOG, CI), and a BMAD or SpecKit source to import.
ac3: in a repo with no records, `next` is `ktb import` when a BMAD or SpecKit source exists, otherwise kb-shape on "what's left".
ac4: the left reply stays under the `reply` token budget.
