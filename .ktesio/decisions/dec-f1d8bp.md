+++
id = "dec-f1d8bp"
kind = "decision"
title = "Changes under .ktesio/ alone skip the repo's commands"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-records-only"
+++

When every changed path is under `.ktesio/`, verify starts none of the repo's commands. Given a finished id it saves them as a follow-up titled `Update records for <goal>` and counts nothing; free-text verify takes them too. Planned work still fails with "no changes" unless everything it names is under `.ktesio/`. Why: decisions and lessons written once a slice ended had no route in through verify.
