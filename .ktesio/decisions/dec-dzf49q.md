+++
id = "dec-dzf49q"
kind = "decision"
title = "pack resolves a tsk- id to its planned task"
created = "2026-12-08"
links = ["implements:int-a9tm84"]
paths = ["crates/ktesio-context/src/lib.rs"]
tags = ["pack"]
subject = "pack-task"
+++

`pack` reads `tsk-` plus six characters (as `verify` reads it) as a planned task. Its Task section gives the task's id, kind, tier, goal, paths, check, intent and the line of each acceptance check it covers. The task's `files` are the scope (its intent's `paths` when it has none), its goal is the search text, and its intent, the records the intent links to and its assumptions are named records. An unknown task id is a usage error. The task row is part of the pack cache key: amending a plan changes run state, which no sync sees. An intent restated since the plan is followed to its live head. The task is read with `ktesio_guard::task`, the reader `verify` and `run` use.

Not chosen: turning the id into text, paths and ids in the CLI and MCP callers (the pack would lose the check and the acceptance text, and both callers would repeat it); the intent in full under Task (a goal intent can be long; as a named record it drops to one line when the budget is tight).

The size in #230 was no miscount: `tokens` is the bytes / 3.5 estimate of the pack returned (16,689 against 15,840 cl100k tokens for a deep pack here), and the reply adds only JSON escapes. Unrelated records and code filled the deep budget.

Why: #230, an agent following ktb-build got no task in its pack.
