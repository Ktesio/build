+++
id = "dec-8ng09t"
kind = "decision"
title = "Slice revert and reject revert share one helper"
created = "2026-12-11"
links = ["depends_on:dec-4sx8xk", "depends_on:dec-tpcrq0"]
paths = ["crates/ktesio-verify/src/digest.rs", "crates/ktesio-verify/src/revert.rs"]
tags = ["git", "unattended"]
subject = "revert-helper"
+++

Closing a slice with `--revert` and `reject --revert` share one helper in ktesio-verify: `git revert --no-commit` over the named commits, newest first, then `.ktesio/` restored from HEAD, one commit, and `git revert --abort` on any failure so the tree and index stay as they were. Why: two copies of the same git sequence drift (dec-4sx8xk keeps records through a revert; both paths must). Not chosen: a second copy in ktesio-guard. Taken unattended: the recommended option of the plan card.
