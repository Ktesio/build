+++
id = "int-x69hgp"
kind = "intent"
title = "Shared checkouts: verify keeps other sessions' edits apart"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["verify"]
+++

ac1: stages the task's `files`, staged paths and its slice's linked records; names the rest in `left_out`; deletions go in; restores the index on failure.
ac2: a sibling's edit and another session's new file stay out.
ac3: only unnamed paths fail; a follow-up covers done tasks; free text and tasks without `files` are unchanged.
