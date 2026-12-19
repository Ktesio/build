+++
id = "dec-vn1req"
kind = "decision"
title = "Check unresolved record globs against tracked files still on disk"
created = "2026-12-19"
links = ["implements:int-a5z24j", "depends_on:dec-hv387f"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

For a glob the code index misses in a Git checkout, `check` shares one lazy `git ls-files -z` result across records in scope and applies `path_matches` to those names. Only matching paths need a file check on disk. A deletion can still be in the Git index, and a directory alone cannot satisfy a glob. Literal paths keep their case-aware disk lookup.

The code index skips Markdown and assets. Walking the tree would pick up ignored files, and passing globs to Git would change how they match. A failed listing returns the Git error (exit 3), since it cannot establish whether a match exists.
