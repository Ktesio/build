+++
id = "dec-tpcrq0"
kind = "decision"
title = "Backing out a dropped direction reverts only the commits named, from the CLI"
created = "2026-12-11"
links = ["depends_on:dec-4sx8xk", "depends_on:dec-yq0md3"]
supersedes = ["dec-8nkqjp"]
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["git", "public-api"]
subject = "pivot-revert"
+++

Backing out the code of a dropped direction is never automatic and never all-or-nothing. `plan --close` (CLI and MCP) lists the slice's commits in its reply (those on HEAD carrying its `Ktesio-Slice:` trailer) and reverts nothing. `ktb plan --close SLICE --revert SHA` (repeatable, CLI only) reverts exactly the commits named, newest first, in one commit, and keeps every `.ktesio/` record, as `reject --revert` does (dec-4sx8xk). A sha that is not one of the slice's commits, a dirty tree, or a revert that conflicts is refused and leaves the tree and index as they were. The `ktb-pivot` skill shows the list and asks which to back out, with none as the default; when a pivot changes only part of a commit, it prefers a forward fix as a task of the new slice.

Why: a pivot often changes only part of what was committed. Reverting a whole slice by default would undo work that still holds, and a hand `git revert` bypasses verify, which `ktb-build` forbids. Revert is CLI only because the MCP tool schemas sit at their 1,500-token budget (about 1,498): a host runs the command in its shell once the person has named the commits.

Not chosen: `--revert` that reverts the whole slice; reverting when a decision is superseded (what was "built on" a decision is inferred from paths and calls, so it can over-reach); a `revert` field in the MCP `plan` schema (over the schema budget, or a trim of other tools' descriptions).
