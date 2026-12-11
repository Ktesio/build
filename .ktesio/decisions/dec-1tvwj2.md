+++
id = "dec-1tvwj2"
kind = "decision"
title = "A slice stranded by an intent rewrite is named by status, never carried"
created = "2026-12-11"
links = ["depends_on:dec-vyps42", "depends_on:dec-yq0md3"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["status"]
subject = "stranded-slice"
+++

An open slice whose intent was superseded by a rewrite (another body, so its checks may differ) is not carried to the new intent, as dec-vyps42 settled, and is no longer dropped silently either. `status` names it: its `next` gives `ktb plan --close <slice>` as the `cmd`, and `why` names the slice, the superseded intent and the live one, and says to close it or plan the live intent. `status --left` lists it with its done and unfinished task counts. A slice whose intent moved by status only is still carried and never reported this way.

Why: after a rewrite, `status` stopped offering the slice and offered the new intent, leaving the old slice open in run state with nothing saying so.
