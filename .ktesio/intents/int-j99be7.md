+++
id = "int-j99be7"
kind = "intent"
title = "check leaves citations of an intent restated only in status alone"
created = "2026-12-08"
paths = ["crates/ktesio-verify/src/citations.rs"]
tags = ["check"]
+++

Closing a slice restates its intents with `ktb record intent --supersedes ID --state done`: same body and checks, a new id. `check` then gave a `stale-citation` for every file citing the old id, including the `int-…#acN` test comments `verify` asked for while the work was open, so each closeout either piled up warnings or rewrote source comments (#222). `status` already counts such a restatement as the same intent; `check` should agree. For anyone closing work with ktb.

Out of scope: decisions and other kinds, rewriting citations, keeping the id when the status changes.

ac1: after `ktb record intent --supersedes ID --state done`, `ktb check` and `ktb check --all` give no `stale-citation` for a file that cites ID.
ac2: an intent restated with another body still gives a `stale-citation` naming the live id, and a citation of an id before that rewrite stays stale when status-only restatements follow it.
ac3: an id restated only in status after a rewrite is not stale: a file citing the rewritten intent gets no finding once its status changes.
