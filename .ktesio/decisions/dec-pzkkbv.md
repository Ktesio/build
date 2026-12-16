+++
id = "dec-pzkkbv"
kind = "decision"
title = "A verify commit is the tree its checks started on"
created = "2026-12-16"
links = ["implements:int-15zrzw", "depends_on:dec-sra1ef", "depends_on:dec-rnygjk"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/tests/verify_scope_matrix.rs"]
tags = ["verify"]
subject = "verify-commit-tree"
+++

A verify commit is the tree as it was when verify started, less what it leaves out:

- A path goes in whole, however much of it is staged: the checks ran on the whole file. Committing only the staged hunks would commit what no check saw.
- A planned task's file with a staged deletion that is still in the tree counts as there, so it stays tracked, unless an ignore rule covers it: then the deletion goes in. `git commit --only` can't do that beside a sibling's staged changes, so verify says so and commits nothing.
- Untracked files are the ones listed at the start. `git add -A` took whatever the checks wrote since; free text, no `files` and a merge now stage tracked changes plus those still there. They still take the index and tracked files as they are then (dec-sra1ef).
- A rename only noted with `git add -N` is two changes, its old name's deletion and its new name. A staged one still counts by its new path (dec-rnygjk).
- A failed commit restores `git add -N` marks with the rest, since a tree object can't hold them.

`verify_scope_matrix.rs` states these once over a table; a new scope bug is a row there. Not chosen: one function for all the scope rules in the same change, which is easier to do with the table green.
