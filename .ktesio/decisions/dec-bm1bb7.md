+++
id = "dec-bm1bb7"
kind = "decision"
title = "Explicit risk requests triage for one task and sets a balanced floor"
created = "2026-12-19"
links = ["implements:int-5vh17v"]
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["routing"]
subject = "explicit-task-risk"
+++

A new directory gives the planner little evidence about risk. Accept a boolean risk flag on a planned task through either interface. Keep it with that task through amendments and replans. Default old cache rows to false. A prior verdict on unflagged work or a different task of the same kind cannot stand in for reviewing the flagged work. Respect a higher existing floor.

People can identify a sensitive new surface before paths or outcomes exist. Guessing from goal text would also promote unrelated documentation and miss custom terminology.
