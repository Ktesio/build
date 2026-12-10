+++
id = "dec-fmf62h"
kind = "decision"
title = "verify holds a commit that would leave out a tracked change the checks ran with"
created = "2026-12-09"
links = ["implements:int-fgx9yp", "depends_on:dec-jknh7p", "depends_on:dec-4zgv34"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

With `--commit`, a planned commit is held when the checks passed with a tracked change in the tree that the commit would leave out: not a record, and not a file a sibling in its parallel group names while not done (it commits its own). A commit of records alone, or one no check ran for, is never held. A hold answers `next: pause` with the changes and the hand-commit message, as dec-4zgv34 gives for a held commit, and like a leash pause it is no attempt: no outcome, so `ktb run` neither escalates nor stashes over another session's edit. Staging a change makes it part of the commit; the tree's cache key ignores staging, so a check whose command stays the same is not run again. It costs one diff and only when something is left out. Not chosen: checking exactly what is committed, which means hiding other sessions' edits while the checks run, or a second checkout with a cold build; `retry`, which under `ktb run` escalates and then stashes the other session's edits; holding on new untracked files, mostly other sessions' notes in a shared checkout. A tracked edit by another session in the same checkout now holds the commit until it is committed or the person commits by hand. Left open: `ktb run` verifies a group's members one after another and no status says one is running, so an edit to a later sibling's file is not held there. Why: a verified commit failed its own type-check (#245).
