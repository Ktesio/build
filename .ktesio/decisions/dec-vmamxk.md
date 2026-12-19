+++
id = "dec-vmamxk"
kind = "decision"
title = "Verify excludes the same managed paths as progress and holds omitted proof"
created = "2026-12-19"
links = ["implements:int-875yf7", "depends_on:dec-zrv2ej", "depends_on:dec-sz77na"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["verify", "status"]
+++

Progress and verify share the four managed roots excluded from citation searches. The repo's index skips still apply only to signals in that scan. Verify keeps the path with each match from its one grep so it can tell when a check is cited only by untracked files the commit would omit. Feed those paths into the existing commit hold, including files present before planning that the review of newly added lines never sees. Another eligible citation that will remain in the tree suffices for that check. The existing holds on added lines still apply. Docs and chores keep their trailer rule.

Why: verify could pass on a record or installed example that status ignored, or leave out the only citing script and claim the task was done. Requiring a tests folder would also lose inline tests and scripts.
