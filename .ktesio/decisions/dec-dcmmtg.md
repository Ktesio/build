+++
id = "dec-dcmmtg"
kind = "decision"
title = "Recheck sibling content and reserve the scan copy before writing"
created = "2026-12-18"
links = ["depends_on:dec-et9pqk", "implements:int-gc2p19"]
paths = ["crates/ktesio-store/src/lib.rs"]
+++

A file in another worktree can have the same size and timestamp but different bytes. Mark copied file times as smudged (-1) inside the seed transaction. The first sync hashes local files and reuses symbols only on a hash match. A scan copy must create its temporary file exclusively and leave a collision untouched.
