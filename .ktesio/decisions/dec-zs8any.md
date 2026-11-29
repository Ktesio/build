+++
id = "dec-zs8any"
kind = "decision"
title = "Import names tracker stories a merge commit already landed, and keeps the tracker's status"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d", "depends_on:dec-wtabcd"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-tracker-merged"
+++

Import cross-checks the tracker with one `git log` of subjects on HEAD since the tracker file was first committed (at most 20,000), run only when a story key is not marked done: a squash merge ending `(N-M) (#N)` or scoped `type(N-M):`, or a merged branch with an `N-M-...` part (GitHub, GitLab, Bitbucket and remote-tracking merge subjects), means story N-M was merged, unless a later `Revert "..."` names it. Each such story is listed in `tracker.merged` with its status and the commit, and the human reply says the tracker may be behind. It is a warning: statuses still come from the tracker, since a merge can land part of a story. Why: a tracker listed four merged stories as in review or in progress, and import made them open work.
