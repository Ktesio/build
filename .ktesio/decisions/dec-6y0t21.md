+++
id = "dec-6y0t21"
kind = "decision"
title = "verify reads a task the branch's commits name when this checkout never planned it"
created = "2026-12-11"
links = ["implements:int-4scabw", "depends_on:dec-w5n390", "depends_on:dec-c01ssz"]
paths = ["crates/ktesio-model/src/branch.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "branch-review"
+++

`verify` on a `tsk-` id missing from this checkout's run state reads it from the branch's own commits, the ones `status` reads for `review` (past `origin/HEAD`, `origin/main`, `origin/master`, `main`, `master`): the commit naming it in `Ktesio-Task:` gives its slice, intent and assumptions, its first commit the goal and kind. It is a done task, so the change is a follow-up: checked, committed with its trailers, no attempt. Its scope is every file its slice's commits on the branch changed, as a follow-up where the slice was planned may touch any done task's files. It is refused when only follow-ups or no files are on the branch. Lenses come from the change alone; the task's own check is not known there. Only this checkout's run state is written, and no `slice-closed` move fires from it. Not chosen: reading the planning worktree's cache (dec-w5n390 ruled it out; writing there would mix two checkouts' state); planning a new slice for the fixes (they land outside the slice `status` names). Why: a review in a second worktree couldn't land its fixes on the slice (#272).
