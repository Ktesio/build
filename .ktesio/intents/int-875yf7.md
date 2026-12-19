+++
id = "int-875yf7"
kind = "intent"
title = "Count acceptance citations in the same paths in verify and progress"
created = "2026-12-19"
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-verify/src/lib.rs"]
+++

Managed records and host files can satisfy a reference that status excludes.
Out of scope: requiring tests to live in a directory with a specific name.

ac1: A citation in .ktesio, .agents, .claude or .codex alone cannot satisfy a code task or authorize a commit.
ac2: Staged inline tests, scripts, citations under an index skip and docs/chore trailers still work. Status agrees after commit and omitted untracked evidence cannot silently authorize it.
