+++
id = "dec-54sp4c"
kind = "decision"
title = "A re-plan continues the slice's tasks instead of re-issuing them"
created = "2026-11-29"
links = ["implements:int-e4tm0h"]
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["guard"]
subject = "replan-stable-ids"
+++

A planned task continues an old one when it carries its `id` or has its goal: the row is updated in place, so the id, attempts and escalated tier survive. A finished one only moves; a changed, stopped or skipped one starts over; what the plan leaves out is dropped unless finished. `amend` sends only the changes. `id` also names a task for `depends`, which takes positions or ids. Why: every re-plan gave finished tasks new ids and a second, planned copy, so `status` pointed at finished work.
