+++
id = "dec-rf6mq0"
kind = "decision"
title = "Checks that need a clean tree stop the task"
created = "2026-11-28"
paths = ["crates/ktesio-verify/src/run.rs"]
tags = ["run"]
subject = "verify-clean-tree"
+++

Checks still run before the commit; output asking for a clean tree (`--allow-dirty`) answers `stop` with that hint. Why: committing first runs hooks and leaves commits to undo.
