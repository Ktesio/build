+++
id = "dec-yq4kdm"
kind = "decision"
title = "Report sibling citations separately from verified commits and local progress"
created = "2026-12-19"
links = ["implements:int-9t65dk"]
paths = ["crates/ktesio-cli/src/worktrees.rs", "crates/ktesio-store/src/lib.rs"]
tags = ["status"]
subject = "sibling-branch-evidence"
+++

Only the explicit status --left --worktrees view inspects other local branches. For each missing criterion on the page, credit no work locally. Use Git blame at the sibling tip to identify the unmerged commit behind a surviving citation. Read the local Git objects from this checkout with lazy fetching and text conversion disabled. Ignore detached and removed checkouts.

Label a commit verified only when a valid task trailer matches a passing outcome for that exact SHA in the sibling cache. Open only vetted, settled caches in immutable mode. If the cache is missing or unsafe to read, show a reference. A trailer alone can be copied, and an outcome says nothing about a particular test assertion. Changing normal progress or merge checks would give unmerged experiments authority they do not have.
