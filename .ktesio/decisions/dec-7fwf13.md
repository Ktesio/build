+++
id = "dec-7fwf13"
kind = "decision"
title = "plan with only a slice re-plans it as it stands"
created = "2026-12-08"
links = ["implements:int-v6pvrx"]
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["plan"]
subject = "plan-slice-only"
+++

`plan` with `slice` and no `tasks` or `calls` re-plans that slice as it stands: it takes the `amend` path with no task changes, so tasks keep their ids and fields, done tasks stay done, and `triage` verdicts (by index or task id) apply. That is the call the ktb-build skill describes for triage verdicts and after a question card is answered. Without a `slice`, an empty plan is still refused with "plan needs tasks or calls". Not chosen: changing the skill to send `amend` with every task id (more tokens per call, and every host's installed skill would have to change before it worked); refusing with a hint (the call's meaning is not in doubt). Why: an agent following the skill had its triage verdicts refused (#229).
