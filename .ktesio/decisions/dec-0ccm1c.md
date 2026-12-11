+++
id = "dec-0ccm1c"
kind = "decision"
title = "A slice stranded by an intent rewrite is named by status and moves nothing"
created = "2026-12-11"
links = ["depends_on:dec-vyps42", "depends_on:dec-yq0md3", "implements:int-bm9mtg"]
supersedes = ["dec-1tvwj2"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-guard/src/lib.rs", "crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["status"]
subject = "stranded-slice"
+++

An open slice whose intent was superseded by a rewrite (another body, so its checks may differ) is not carried to the new intent, as dec-vyps42 settled, and is no longer dropped silently either. `status` names it, including when its unfinished tasks are only stopped or failed: `next` gives `ktb plan --close <slice>` as the `cmd`, and `why` names the slice, the superseded intent and the live one (says when the live one is done or on hold). `status --left` lists it under `left.slice` with `done`, `unfinished`, `stranded` and `live`. One predicate in `ktesio-model` decides "stranded", and every writer uses it: a stranded slice fires no `slice-closed` move when it is closed or when its last task is verified, and no `task-stopped` move, since it never built the live intent; `plan --close` says so in `warn`. Re-planning a stranded slice with another intent is refused with the close command. A slice whose intent moved by status only is still carried and never reported this way.

Why: after a rewrite, `status` stopped offering the slice and offered the new intent, leaving the old slice open in run state with nothing saying so; and a close or a last verify moved the rewritten intent, which the slice had not built.

Not chosen: carrying the slice to the live intent (its checks may differ); closing it automatically (the person decides whether its work stands); re-pointing it on a re-plan (the tasks were planned for the old checks).
