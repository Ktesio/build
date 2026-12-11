+++
id = "dec-8nkqjp"
kind = "decision"
title = "Backing out a dropped direction reverts only the commits the person names"
created = "2026-12-11"
links = ["depends_on:dec-4sx8xk", "depends_on:dec-yq0md3"]
paths = ["crates/ktesio-cli/src", "crates/ktesio-verify/src"]
tags = ["git", "public-api"]
subject = "pivot-revert"
+++

Backing out the code of a dropped direction is never automatic and never all-or-nothing. `plan --close` lists the slice's commits (those on HEAD carrying its `Ktesio-Slice:` trailer) and reverts nothing. `--revert SHA` (repeatable; `revert: [sha]` over MCP) reverts exactly the commits named, in one commit, and keeps every `.ktesio/` record, as `reject --revert` does (dec-4sx8xk). A sha that is not one of the slice's commits, or a revert that conflicts, is refused and leaves the tree and index as they were. The `ktb-pivot` skill shows the list and asks which to back out, with none as the default; when a pivot changes only part of a commit, it prefers a forward fix as a task of the new slice.

Why: a pivot often changes only part of what was committed. Reverting a whole slice by default would undo work that still holds, and a hand `git revert` bypasses verify, which `ktb-build` forbids.

Not chosen: `--revert` that reverts the whole slice; reverting when a decision is superseded (what was "built on" a decision is inferred from paths and calls, so it can over-reach).
