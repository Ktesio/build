+++
id = "int-9t65dk"
kind = "intent"
title = "Show sibling worktree evidence without granting credit to unmerged work"
created = "2026-12-19"
paths = ["crates/ktesio-model/src/branch.rs", "crates/ktesio-model/src/lib.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/src/help.txt"]
+++

Separate local branches can verify related work independently. A read-only view lets a planner see what may already exist without replacing current-branch evidence.

Out of scope: altering unrelated commands, adding dependencies or reducing existing safeguards.

ac1: An opt-in ktb status --left --worktrees view reports branch, commit and relevant missing criteria on sibling worktree branches. Distinguish references from verification evidence and show the result in JSON and text.
ac2: Keep status counts, next steps, verification, caches and branch state unchanged. Never fetch, check out another branch or run project code. Deduplicate commits reachable from HEAD and handle removed worktrees.
ac3: Exercise verified, reference-only, merged, unrelated, missing and stale worktree cases. Document scope, limits and failure handling.
