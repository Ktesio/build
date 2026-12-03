+++
id = "dec-fh6bnj"
kind = "decision"
title = "A new record file is no change to a record over its folder"
created = "2026-12-03"
links = ["implements:int-dzytge", "depends_on:dec-pyed2n"]
paths = ["crates/ktesio-verify/src/check.rs", "crates/ktesio-verify/src/confirm.rs"]
tags = ["check"]
+++

A record file under `.ktesio/` (`.ktesio/<kind folder>/<prefix>-<id>.md`) that is new since a record covering it is left out of its `stale` files in both scopes, and `check --confirm` (dec-pyed2n) does not list it. New means not committed, or added in the commit that added the covering record (its own file too) or in one that commit does not reach (`git rev-list <commit>..HEAD`: a later commit, or a branch merged since); the newest adding commit of each record file comes from one `git log --no-renames --diff-filter=A -z` per `check`. A record new since then says nothing about what the covering record was written over, whatever is done to it later; an edit or deletion of a record the covering commit already had still counts, as does a new file in any other folder. When the covering record is not committed, nothing is left out. Not chosen: keeping new records stale until the first confirmation, which still nags after every decision over a folder; ordering by commit date, which misreads merged branches; a warning at confirm time to narrow `paths`, which leaves the noise. Why: confirmations over `.ktesio/decisions` lapsed on the next record (#196).
