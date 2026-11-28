+++
id = "dec-19exsh"
kind = "decision"
title = "`command not found` in a check stops the task"
created = "2026-11-28"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["run"]
subject = "verify-missing-tool"
+++

Verify answers `stop` when a failed check prints `command not found` or `No module named pytest`. Why: sessions may not install.
