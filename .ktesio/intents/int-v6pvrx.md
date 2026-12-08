+++
id = "int-v6pvrx"
kind = "intent"
title = "plan re-plans a slice sent with no tasks, as the build skill asks"
created = "2026-12-08"
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["plan"]
+++

The ktb-build skill has an agent call `plan` again with the same `slice` and no `tasks` or `calls`: to hand back verdicts on vague tasks, and after a question card is answered. `plan` refused that call with "plan needs tasks or calls" (#229), so an agent following the skill got stuck or had to guess `amend` with every task id. For agents running ktb-build.

Out of scope: changing what an amend or a full re-plan does, the skill's wording.

ac1: `plan` with `slice` and verdicts only re-plans that slice's tasks as they stand: the tasks keep their ids and a task with a verdict gets its tier.
ac2: `plan` with only `slice` re-plans the slice as it stands, its task ids unchanged.
ac3: `plan` with neither tasks, calls nor slice is still refused with "plan needs tasks or calls".
