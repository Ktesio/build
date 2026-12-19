+++
id = "dec-exwzeq"
kind = "decision"
title = "Digest, rollback and progress read the same final trailer block"
created = "2026-12-19"
links = ["implements:int-8638wp", "depends_on:dec-11395z", "depends_on:dec-w5n390"]
paths = ["crates/ktesio-verify/src/digest.rs", "crates/ktesio-model/src/progress.rs"]
tags = ["digest", "git"]
subject = "build-evidence-footers"
+++

Use Git's message search to select candidates. Read complete messages in each existing log walk, separated by NUL, and parse their last paragraph in Rust. Progress applies the same rule to the pending message. A subject, example in prose or a fenced block can contain the exact words of a trailer. Git's own trailer output drops even genuine checks beside a tracker line such as `Refs ABC-12`.

Allow tracker references and credit trailers in the block. Require the exact prefix and six characters from the ID alphabet for task, intent and assumption values. A squash keeps one digest row under its first valid task ID and carries the valid assumptions in order. Count or roll back that commit once per assumption, even when its trailer repeats. Docs and chore commits still claim checks through `Ktesio-Checks`.
