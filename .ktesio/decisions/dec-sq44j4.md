+++
id = "dec-sq44j4"
kind = "decision"
title = "Tiers come from cheap signals, then outcomes; triage only near a boundary"
created = "2026-11-29"
links = ["implements:int-rjk94g"]
supersedes = ["dec-s7q08b"]
paths = ["crates/ktesio-guard/src/route.rs"]
tags = ["routing"]
subject = "tier-routing"
+++

Score from files/lines, dependents in the module graph, contracts, a test-coverage heuristic, kind and risk tags (floor balanced). Listed paths are a scope, not a size: files named exactly count; under a folder or glob only the files holding the `match` text count, and without one it is one file of unknown size, sent to triage. Dependents are distinct modules outside the change. A docs or comments change scores size only, large from 30 files. Outcomes override heuristics: the cheapest tier a kind passes first try at least 80% of the time over 3+ samples wins; about 1 in 10 tasks probes one tier down. The triage agent is asked only at scores 1 and 4, for vague tasks or unknown size, and its verdict is cached per kind. Why: a model call per routing decision would cost more than the savings, and a comment sweep sized by its whole folders was rated deep.
