---
name: ktb-pivot
description: "Walk a change of direction mid-build: supersede the intent and decisions that changed, re-plan or close the open slice, and back out only the commits the person names. Use when, after work was planned or committed, the person says do it differently, drop that, redo X, change of plan, back that out or we're going another way."
---

# ktb-pivot

Follow `ktb-workflow` for current scope, grouped questions, controlled writes and tracker reconciliation.

Goal: change direction without losing work that still holds. Records are never edited, only superseded; code is reverted only when the person names the commits.

1. Read where things stand: `status` (its `next` may already say to close a stranded slice), the open slice's tasks, and `recall` for the intent and decisions the change touches (CLI: `ktb status --json`, `ktb recall --text "<topic>" --json`).
2. Ask the person, in one message, only what you cannot tell: which intent or decisions change, and whether the slice's finished work still holds. Unattended: assume nothing is reverted.
3. Supersede, never edit:
   - the intent: `record` with `supersedes` (new body and checks; CLI: `ktb record intent --title T --supersedes ID < body`). A status change only: `ktb record intent --supersedes ID --state S`.
   - each decision that no longer holds: `record decision --supersedes ID`. Show the person its `built_on` (commits and unfinished tasks built on the old choice) before going on.
4. The open slice: after a status-only move it follows the intent, so re-plan it (`plan` with `slice`) or amend its tasks. After any new body the slice is stranded (its checks may differ) and a re-plan onto the new intent is refused: close it with `plan` `{slice, close: true}` (CLI: `ktb plan --close SLICE`). Its reply lists the slice's `commits`.
5. Backing out code: show those commits and ask which to revert; none by default. For managed projects plan a scoped forward fix for those changes and verify through the runner. Only in a legacy checkout revert the named commits with `ktb plan --close SLICE --revert SHA` (CLI only; repeat `--revert` per sha). It is refused on a dirty tree, an unknown or already reverted sha, a merge commit, or a git operation in progress: say why and stop. When the pivot changes only part of a commit, do not revert: fix it forward as a task of the new slice. After a revert, run the repo's checks (its `[verify] commands`, or its test command) before planning again.
6. A guess that turned out wrong is an assumption, not a pivot: reject with a note. Only in a legacy checkout use `digest {reject, note, revert}` (CLI: `ktb reject ID --note T [--revert]`).
7. Then `ktb-build` on the live intent (Codex: `$ktb-build`).

Never: edit a record, run `git revert` or commit by hand, or revert a commit the person did not name.

Reply in at most 6 lines: what was superseded, closed and reverted (shas), and the next command.
