+++
id = "dec-93zkxq"
kind = "decision"
title = "A depends_on chain may share a subject"
created = "2026-11-28"
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["records"]
subject = "check-subject-chain"
+++

On one subject, only decisions no other one there `depends_on` count for a contradiction. Why: the release decisions extend each other.
