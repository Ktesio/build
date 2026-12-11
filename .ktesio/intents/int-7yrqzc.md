+++
id = "int-7yrqzc"
kind = "intent"
title = "Closing a slice lists its commits and reverts only the ones named"
created = "2026-12-11"
links = ["depends_on:dec-8nkqjp"]
paths = ["crates/ktesio-cli/src"]
tags = ["git"]
+++

When a direction is dropped, a person needs to see what the slice committed and back out only what no longer holds, through ktb, not a hand `git revert` (dec-8nkqjp). Reverting stays case by case: nothing is reverted unless the person names the commit.

Out of scope: reverting part of a commit (that is a forward fix in the new slice); reverting commits of other slices.

ac1: `ktb plan --close SLICE --json` lists in `commits` each commit on HEAD that carries `Ktesio-Slice: SLICE`, with its sha, subject and task id, and reverts nothing.
ac2: `ktb plan --close SLICE --revert SHA` (repeatable; `revert: ["sha"]` over MCP) reverts exactly the named commits in one commit with `Ktesio-Slice:` and `Ktesio-Reverted:` trailers, and every `.ktesio/` record stays as it was at HEAD; the slice's other commits stay.
ac3: a `--revert` sha that is not one of the slice's commits, or a revert that conflicts, is refused with a message naming it, and the tree and index are left as they were.
ac4: `--close` with `--revert` works on a slice that is done as well as on an open one.
ac5: the reverted commits' tasks count as wasted in `digest`'s `wasted_share`.
ac6: the MCP tool schemas stay within their 1,500-token budget (`tests/budgets.rs`).
