+++
id = "dec-7cp4y5"
kind = "decision"
title = "Backing out a dropped direction reverts only live commits the person names"
created = "2026-12-11"
links = ["depends_on:dec-8ng09t", "depends_on:dec-4sx8xk", "depends_on:dec-yq0md3", "implements:int-j6y3t4"]
supersedes = ["dec-tpcrq0"]
paths = ["crates/ktesio-model/src/branch.rs", "crates/ktesio-verify/src/revert.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["git", "public-api"]
subject = "pivot-revert"
+++

Backing out the code of a dropped direction is never automatic and never all-or-nothing. `plan --close` (CLI and MCP) lists the slice's live commits in its reply: those on the checked-out branch whose last paragraph carries the exact trailer line `Ktesio-Slice: SLICE`, newest first, leaving out revert commits and commits a later `Ktesio-Reverted:` trailer names. `ktb plan --close SLICE --revert SHA` (repeatable, CLI only) reverts exactly the commits named, in one commit, keeping `.ktesio/` exactly as at HEAD (dec-8ng09t). It is refused, before any git change, for a slice this checkout's run state doesn't know, a sha that is not one of the slice's live commits, a commit already reverted (the error names the revert), a merge commit, a dirty tree, an operation in progress, or a revert that would overwrite an ignored local file; a conflict or a refused commit is undone. The `ktb-pivot` skill (planned, int-smtjxz) shows the list and asks which to back out, with none as the default; when a pivot changes only part of a commit, it prefers a forward fix as a task of the new slice, and it runs the checks after a revert.

Listing and reverting read the branch's own commits: do them before a squash merge, which puts many tasks' trailers into one commit. Rewriting history after a revert (rebase, cherry-pick) loses the "already reverted" link, since it names the old shas.

Why: a pivot often changes only part of what was committed, so a whole-slice revert would undo work that still holds, and a hand `git revert` bypasses verify. Revert is CLI only because the MCP tool schemas sit at their 1,500-token budget: a host runs the command in its shell once the person has named the commits.

Not chosen: `--revert` of the whole slice; reverting when a decision is superseded (what was "built on" a decision is inferred, so it can over-reach); a `revert` field in the MCP `plan` schema; matching reverted commits by subject or task id across a rebase (guesswork).
