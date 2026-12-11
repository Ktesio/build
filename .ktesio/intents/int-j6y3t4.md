+++
id = "int-j6y3t4"
kind = "intent"
title = "Closing a slice lists its commits and reverts only the ones named"
created = "2026-12-11"
links = ["depends_on:dec-tpcrq0"]
supersedes = ["int-7yrqzc"]
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["git"]
+++

When a direction is dropped, a person needs to see what the slice committed and back out only what no longer holds, through ktb, not a hand `git revert`. Reverting stays case by case: nothing is reverted unless the person names the commit.

Out of scope: reverting part of a commit (that is a forward fix in the new slice); reverting commits of other slices; a `revert` field in the MCP schema.

ac1: `ktb plan --close SLICE --json` (and the MCP `plan` tool with `slice` and `close`) lists in `commits` each commit on HEAD that carries `Ktesio-Slice: SLICE`, with its sha, subject and task id, and reverts nothing.
ac2: `ktb plan --close SLICE --revert SHA` (repeatable) reverts exactly the named commits in one commit with `Ktesio-Slice:` and `Ktesio-Reverted:` trailers, and every `.ktesio/` record stays as it was at HEAD; the slice's other commits stay.
ac3: a `--revert` sha that is not one of the slice's commits, a dirty tree, or a revert that conflicts is refused with a message naming the cause, and the tree and index are left as they were.
ac4: `--close` with `--revert` works on a slice that is done as well as on an open one.
ac5: the reverted commits' outcomes count as wasted in `digest`'s `wasted_share`.
