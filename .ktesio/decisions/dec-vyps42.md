+++
id = "dec-vyps42"
kind = "decision"
title = "A status move carries the slice to the intent's new id"
created = "2026-12-11"
links = ["implements:int-teqmv9", "depends_on:dec-m4b1kp"]
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-verify/src/lib.rs", "crates/ktesio-model/src/progress.rs"]
subject = "slice-intent"
+++

A move or a `--state` restatement still writes a new id. The slice follows it: plan (a re-plan, `--close`, and any open slice of an older id of the same intent, so a plan of the same tasks finds it) and verify point the slice at `status_head`, the live intent that says the same but for its status, when they read the slice, and at the move's id after a move they wrote; their replies give `slice_intent` (`from`, `to`). A slice whose new id's record is gone (a move discarded uncommitted) is not carried back. verify takes citations of any id in that chain, as `status` counts them, and counts a record linking one as the slice's. `status` reads the slice's intent the same way. Why: the slice named the superseded id, so verify asked for citations of it and `status` stopped offering the slice (#265). Not chosen: keeping the id on a status move (records are never edited); rewriting links in records written earlier; following a rewrite with another body, whose checks may differ.
