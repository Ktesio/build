+++
id = "dec-452aw0"
kind = "decision"
title = "Assumptions watch their tasks' files less shared ledgers; a rejection watches none"
created = "2026-12-08"
links = ["implements:int-6hhjdz", "depends_on:dec-4sx8xk"]
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-model/src/config.rs", "crates/ktesio-verify/src/digest.rs"]
tags = ["check"]
subject = "assumption-paths"
+++

An assumption `plan` writes for a call takes as `paths` the files of the tasks that build on it (the call's `depends`, or every task when it has none), less shared files that many slices append to: changelogs and release notes by name (`changelog` in ktesio-model, the list `dated` in citations.rs reads: `CHANGELOG`, `CHANGES`, `HISTORY`, `NEWS`, `RELEASES`, `RELEASE-NOTES`, `release_notes`, any case, as a document or with no extension), anything under `.ktesio/`, and paths or globs in a new `[check] shared` list for a repo's own ledgers (`Check::is_shared`). With nothing left, the assumption has no `paths`: check reads only records with paths for `stale` and `gone`, so it gets neither. The files that score the call, find its tags and match a settling decision are unchanged. `ktb reject` writes its "Rejected:" decision with no `paths` (it records what was tried, not how the code is; it is still linked, tagged and supersedes the assumption); `ktb accept` keeps the assumption's paths. A `[check]` key makes an older ktb refuse `ktesio.toml`, so a repo adds `shared` once everyone has this version. Records already written keep their paths. Not chosen: leaving the files out at `check` time, which would also silence decisions a person scoped to a changelog on purpose; a `shared` list with built-in defaults to override, which a repo cannot extend without restating them. Trade-off: a rejection with no paths is a repo-wide decision, so packs list it as one line in their prefix. Why: 22 of 36 unsettled assumptions in one repo were `stale` within five days from changelog and ledger entries, 16 of them still true, and settled rejections went stale again on the next changelog line (#227, as #196 did for records folders).
