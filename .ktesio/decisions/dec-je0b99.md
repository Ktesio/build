+++
id = "dec-je0b99"
kind = "decision"
title = "A sign-off cannot turn prose into build evidence"
created = "2026-12-19"
links = ["implements:int-8638wp", "depends_on:dec-exwzeq", "depends_on:dec-11395z"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-verify/src/digest.rs"]
tags = ["digest", "git"]
subject = "signed-footer-evidence"
+++

Git can accept a signed paragraph with as few as one trailer in four lines. Keep credits, issue closers and supported tracker lines, but reject unknown prose even beside a sign-off. Verify starts a separate paragraph in that case. Otherwise an example can count as a task or cause reject --revert to undo unrelated work.

When the tracker format is just `{ref}`, match a multiword line against the reference of an intent cited in the same footer. This preserves document headings without treating the placeholder as a wildcard for prose. Use the records already read for progress and digest and load intents once for a standalone rollback lookup. Keep the existing Git history walks and docs and chore check claims.
