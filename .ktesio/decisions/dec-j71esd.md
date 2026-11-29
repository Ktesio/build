+++
id = "dec-j71esd"
kind = "decision"
title = "A task's acceptance ids name only the plan's intent"
created = "2026-11-29"
links = ["implements:int-4yanya", "depends_on:int-35atjd"]
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["plan"]
subject = "plan-acceptance-ids"
+++

A task's acceptance id may name only the plan's intent or an intent it superseded; the id just before `acN` is the one read. Another intent's id is refused, not kept bare, since `ac_bare` would make the commit claim this intent's check. Why: a migration cited another intent's check to mark old work done. Restating that intent with `--state done` does this without a commit. Not chosen: cross-intent ids for docs and chore tasks, which would widen what a trailer can claim with no change behind it.
