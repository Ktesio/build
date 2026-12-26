---
name: ktb-build
description: "Default for every Ktesio Build code change (feature, fix, refactor or intent id). Use instead of direct edits. Plan, run on the cheapest reliable tier, verify and commit each task."
---

# ktb-build

Start with `ktb-workflow`. Scope all actions through its runner, including steps 4–5. Without MCP use `ktb <tool> --json`.

1. **Context.** `pack` the goal or intent id at `tier: "balanced"`. Read only what it names.
2. **Describe** small tasks, walking skeleton first. Each has `{id, goal, files, check, depends, kind, acs}`. `depends` lists earlier tasks by id or 0-based index. `check` is a command proving completion. `acs` lists intent acceptance ids (`ac1`). For tasks with nothing to test use `kind` `docs` or `chore` so the commit claims them. For sweeps set `files` to folders and `match` to literal text so only matching files count. Use `docs` for comments or docs alone.
   List every choice you'd make without asking as a call `{text, context, why_now, confidence, depends, direction, tags, recommend, options}`. Give honest confidence. `direction` is true if it changes scope or user-facing behaviour, else false. `depends` lists tasks relying on this call (empty means all, costing more).
3. **Plan** with `plan {intent, tasks, calls}`.
   - `card` not empty? Ask with the host's question tool (Claude Code's AskUserQuestion, add "something else" for one option), else show it as given and end the turn. Record each answer as a decision with its call's `subject`. Re-plan the same `slice`.
   - Unattended, leave choices open. Stop dependent work. Never count records tagged `unattended` as approval.
   - For `warn`, `amend` named checks before running and fix or delete any named `team file`.
   - For `needs_triage`, send task id, goal and `why` to `ktb-triage`. Keep task and calls. Return verdicts as `plan` `triage` on that `slice`.
   - Follow decisions cited by `settled`. Each `assume` has a leash.
   - Change tasks via `plan {slice, amend: true, tasks: [{id: "tsk-…", check: "…"}]}`. Ids and done tasks stay.
4. **Run** each `group` in order. In an authorized legacy checkout only, `ktb run <slice> --json` handles steps 4–5. It verifies and commits tasks (do not verify them again). Otherwise follow `run`.
   - `subagent` sends task id, goal and files to the agent in `with`.
   - `exec` runs `with`, task prompt on stdin.
   - `inline` means do it yourself after `pack` with task id and `tier`.
5. **Verify** each task via `verify {task, commit: true, tokens}` (host count, 0 for bookkeeping). Lost reply? Inspect `ktb verify TASK --status` first. Follow `next`.
   - `done` advances. `retry` repeats at the same tier with `failure`. `escalate` reruns at `tier`. On `stop`, stop and report this branch, continuing others. On `verify cancelled`, stop and report without retrying.
   - For `left_out` or a held commit (`pause`), `git add` only the task's files and verify again.
   - If `review.when` is `task`, review now. For each lens in `review.lenses` send it and the diff to a `ktb-review` agent in parallel. Fix blockers and verify again, at most twice.
6. **Finish.** Review the slice diff likewise using `status` `review.lenses` or last verify's (Codex inline, one lens at a time). Commit fixes and records naming slice intent or files via last task's `verify` (no attempt charged). Run ktb-learn after retries or stops. Show `digest` `text` with `peek: true`.

Never skip verify, never commit by hand or edit records (supersede). Between tasks merge via `git merge --no-commit BRANCH`, resolve conflicts, then `verify {task: "merge", commit: true}`. Report evidence and blockers.
