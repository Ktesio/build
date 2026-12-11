+++
id = "dec-nc9x6c"
kind = "decision"
title = "Tasks are sized by file count; users of the files count for interface changes"
created = "2026-12-11"
links = ["implements:int-4rf5s5", "depends_on:dec-aevv0x"]
supersedes = ["dec-ejvt5c"]
paths = ["crates/ktesio-guard/src/route.rs"]
tags = ["routing"]
subject = "tier-routing"
+++

Three of `plan`'s routing signals now measure what they name.

- Size: the file count sets it. `large` needs 6 files; the files' whole length, from 3,000 lines, makes a task `medium` at most (it was large from 3,000 and medium from 1,200). The plan can't know how much of a file a task changes, and a long file is not a large change.
- Users of the touched files score only for a `refactor`, `rename` or `migration` task, or a task tagged `public-api` or `schema`, from `[guard] risk` or a covering record, the same tags as the floor: the tasks that may change what those modules call. For another kind `why` gives the count, not scored.
- With no outcomes for a kind, `why` says `no <kind> outcomes recorded yet`. Outcomes come only from `verify` in this checkout and from shared team counts, so commits made without them, or in another worktree, are not history the router can learn from.

Not chosen: a guessed diff size (nothing in the plan input gives one), reading the kind back from commit subjects (lossy, and it would not change the tier), and a cap of +1 on users for other kinds (a one-file fix would still rise a tier on them alone).

Restated to rest on dec-aevv0x, which superseded dec-sq44j4 (#276): that change routes a triage verdict only to its own task and leaves these sizing signals as they were.
