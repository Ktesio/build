+++
id = "int-v6pvrx"
kind = "intent"
title = "plan re-plans a slice from its id alone, with or without triage verdicts"
created = "2026-12-08"
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["plan"]
+++

The ktb-build skill tells an agent to pass the ktb-triage agent's verdicts back as `plan` `triage` with the same `slice`, and to call `plan` again with the same `slice` after a question card is answered. Both calls carry no `tasks` or `calls`, and `plan` refused them with "plan needs tasks or calls" (#229), so an agent following the skill got stuck or had to guess `amend` with task ids. For agents running ktb-build.

Out of scope: changing what an amend or a full re-plan does, the skill's wording.

ac1: `plan` with `slice` and `triage` only re-plans that slice's tasks as they stand, applying the verdicts: the tasks keep their ids and a triaged task gets the verdict's tier.
ac2: `plan` with only `slice` re-plans the slice as it stands, its task ids unchanged.
ac3: `plan` with neither tasks, calls nor slice is still refused with "plan needs tasks or calls".
