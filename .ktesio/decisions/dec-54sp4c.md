+++
id = "dec-54sp4c"
kind = "decision"
title = "Tasks keep their ids across a re-plan; finished ones are left alone"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["guard"]
subject = "replan-stable-ids"
+++

A planned task that carries an old one's `id`, or its goal, is the same task: the row, id, attempts and tier are kept. Finished ones only move and are never planned again; an edited, stopped or skipped one is; ones the plan leaves out are dropped, finished ones never. `amend` sends only the ones to patch, and ids or positions name earlier ones. Why: finished tasks used to get new ids and a second, planned copy of them, so they were offered as work still to do.
