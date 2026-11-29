+++
id = "dec-f1d8bp"
kind = "decision"
title = "Changes under .ktesio/ alone skip the repo's commands"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-records-only"
+++

When every changed file is under `.ktesio/`, verify runs no detected or configured command. On a done task with `--commit` they become a follow-up titled `Update records for <goal>`, with no outcome; free-text verify takes them too. A planned task still fails with "no changes" unless its `files` are all under `.ktesio/`. Why: decisions and lessons written after a slice had no way in except a hand-made commit.
