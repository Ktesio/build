+++
id = "int-teqmv9"
kind = "intent"
title = "A slice follows its intent through a status move"
created = "2026-12-11"
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["status"]
+++

A status move, by plan, verify, sync or `ktb record intent --supersedes ID --state S`, restates the intent under a new id (#265). The slice kept the old id: verify then asked for tests citing the superseded id and wrote it in `Ktesio-Intent:`, a test citing the live id failed, and `status` stopped offering to resume the slice.
Out of scope: rewriting links in records written earlier, since records are never edited; following an intent rewritten with another body.
ac1: after plan's `planned` move the slice holds the new id, and plan's reply gives `slice_intent` with `from` and `to`.
ac2: verify asks for citations of the live id, takes a test that cites an older id of the same text, writes the live id in `Ktesio-Intent:`, and holds a record that links the old id.
ac3: after a `--state` restatement mid-slice, the next verify carries the slice to the new id and says so in `slice_intent`.
ac4: `status` resumes the open slice after a move, naming the live id.
ac5: an intent rewritten with another body is not followed.
ac6: after a `--state` restatement, a plan of the same tasks without `slice` finds the open slice instead of opening a second, and `plan --close` carries the slice; both say so in `slice_intent`.
