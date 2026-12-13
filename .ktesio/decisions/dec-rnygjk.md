+++
id = "dec-rnygjk"
kind = "decision"
title = "Changed files come from one git status, which may write .git/index"
created = "2026-12-13"
links = ["implements:int-7j94kj"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify", "perf"]
+++

verify, check and digest list the working tree's changes with one `git status --porcelain=v1 -z --untracked-files=all`, not `git diff --name-only HEAD` plus `ls-files --others` (and `rev-parse` before the first commit). A rename or copy counts by its new path; untracked entries come back as their own list, so verify drops its second `ls-files --others` and `held_back` its extra diff, and the commit's status moves reuse the list verify started from. git status writes back the index entries it refreshes when it can take `.git/index.lock`, so ktb may write `.git/index` opportunistically (Islam, 2026-12-12); `GIT_OPTIONAL_LOCKS=0` stops it, and a held lock only skips the write. Why: `git diff HEAD` never writes back racily clean entries, so a fresh clone's files were hashed on every verify (1,746 ms against 414 ms wall measured); git processes drop to 3 for check, 4 for digest, 6 for verify and 16 for `verify --commit`. Risk: a user's git command in the same few ms can meet `index.lock`, as with a shell prompt's `git status`. Not chosen: `update-index --refresh`, an extra process that fails on a held lock. Refines dec-sz77na's cost note.
