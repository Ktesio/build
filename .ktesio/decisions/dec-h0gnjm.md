+++
id = "dec-h0gnjm"
kind = "decision"
title = "Citations follow each selected status change up to a rewrite"
created = "2026-12-19"
links = ["implements:int-ch1f2a", "depends_on:dec-vyps42", "depends_on:dec-9f1y6f", "depends_on:dec-thhfmh"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-verify/src/citations.rs"]
+++

Choose the direct successor by created date and then id before comparing bodies. Walk back from each live head along those edges with a visited set. Only an unbroken path of same_intent pairs carries evidence or a slice. A cycle has no head. A fork that rejoins after a rewrite cannot carry evidence around it through the other branch.

Progress and slices still resolve among intents. The stale-citation check resolves among all records and exempts only status changes between intents. Ordinary links still follow rewrites. The old length limit lost valid tests after 16 moves, and checking just the endpoints carried a slice across a rewrite when the original text came back.
