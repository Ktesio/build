+++
id = "dec-s7q08b"
kind = "decision"
title = "Tiers come from cheap signals, then outcomes; triage only near a boundary"
created = "2026-11-26"
paths = ["crates/ktesio-guard/src/route.rs"]
tags = ["routing"]
subject = "tier-routing"
+++

Score from files/lines, dependents in the module graph, contracts, a test-coverage heuristic, kind and risk tags (floor balanced). Outcomes override heuristics: the cheapest tier a kind passes first try at least 80% of the time over 3+ samples wins; about 1 in 10 tasks probes one tier down. The triage agent is asked only at scores 1 and 4 or for vague tasks, and its verdict is cached per kind. Why: a model call per routing decision would cost more than the savings.
