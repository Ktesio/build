+++
id = "dec-aevv0x"
kind = "decision"
title = "Tiers come from cheap signals, then outcomes; triage only near a boundary, its verdict for its own task"
created = "2026-12-11"
links = ["implements:int-rjk94g", "implements:int-ymvdz3"]
supersedes = ["dec-sq44j4"]
paths = ["crates/ktesio-guard/src/route.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["routing"]
subject = "tier-routing"
+++

Score from files/lines, dependents in the module graph, contracts, a test-coverage heuristic, kind and risk tags (floor balanced). Outcomes override heuristics: the cheapest tier a kind passes first try at least 80% of the time over 3+ samples wins; about 1 in 10 tasks probes one tier down. The triage agent is asked only at scores 1 and 4, for vague tasks or unknown size, and not again for a kind it has answered in this checkout. Its verdict sets the tier and effort of the task it was given for only, kept per task id while goal, files and check stay the same (outcomes and an escalation still win); a later task of that kind keeps its own score, and `why` names the triaged task. Why: a model call per routing decision would cost more than the savings, and another task's tier handed on unseen is a guess (#267). Not chosen: dropping the skip by kind (one more call per task).

Size: listed paths are a scope, not a size. Files named exactly count; under a folder or glob only the files holding the `match` text count, and without one it is one file of unknown size. Dependents are distinct modules outside the change. A docs or comments change scores size only, large from 30 files. Why: a comment sweep sized by its whole folders was rated deep.
