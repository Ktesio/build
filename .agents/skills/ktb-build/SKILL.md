---
name: ktb-build
description: "Default for every Ktesio Build code change (feature, fix, refactor or intent id). Use instead of direct edits. Plan, run on the cheapest reliable tier, verify and commit each task."
---

# ktb-build

Rust picks tiers, models, asks and groups. Without MCP use `ktb <tool> --json`. Redirect a JSON file to plan's stdin so the shell leaves checks intact.

1. **Context.** `pack` the goal or intent id at `tier: "balanced"`. Read only what it names.
2. **Describe** small tasks, walking skeleton first. Each has `{id, goal, files, check, depends, kind, acs}`. For example, `{"id":"api","goal":"Add API","files":["src/api.rs"],"check":"cargo test api","depends":["model"]}`. `depends` lists earlier tasks by id or 0-based index. `check` is a command proving completion. `acs` lists intent acceptance ids (`ac1`). For tasks with nothing to test use `kind` `docs` or `chore` so the commit claims them. For sweeps set `files` to folders and `match` to literal text so only matching files count. Use `docs` for comments or docs alone.
   List every choice you'd make without asking as a call `{text, confidence, depends, direction, tags, recommend, options}`. Give honest confidence. `direction` is true if it changes scope or user-facing behaviour, else false. `depends` lists tasks relying on this call (empty means all, costing more).
3. **Plan** with `plan {intent, tasks, calls}`.
   - `card` not empty? Ask with the host's question tool (Claude Code's AskUserQuestion, add "something else" for one option), else show it as given and end the turn. Record each answer as a decision with its call's `subject`. Re-plan the same `slice`.
   - Unattended (print mode or told nobody will answer), don't wait. Record recommendations as decisions tagged `unattended` with each `subject`. Re-plan the same `slice`.
   - For `warn`, `amend` named checks before running and fix or delete any named `team file`.
   - For `needs_triage`, send task and `why` to `ktb-triage`. Return verdicts as `plan` `triage` on that `slice`.
   - Follow decisions cited by `settled`. Each `assume` has a leash.
   - Change tasks via `plan {slice, amend: true, tasks: [{id: "tsk-…", check: "…"}]}`. Ids and done tasks stay.
4. **Run** each `group` in order. Tasks within a group may run in parallel. Unattended, `ktb run <slice> --json` handles steps 4–5. It verifies and commits tasks (do not verify them again). Otherwise follow `run`.
   - `subagent` sends task id, goal and files to the agent in `with`.
   - `exec` runs `with`, task prompt on stdin.
   - `inline` means do it yourself after `pack` with task id and `tier`.
5. **Verify** each task via `verify {task, commit: true, tokens}` (host count, 0 for bookkeeping). Follow `next`.
   - `done` advances. `retry` repeats at the same tier with `failure`. `escalate` reruns at `tier`. On `stop`, stop and report this branch, continuing others. On `verify cancelled`, stop and report without retrying.
   - For `left_out` or a held commit (`pause`), `git add` only the task's files and verify again.
   - If `review.when` is `task`, review now. For each lens in `review.lenses` send it and the diff to a `ktb-review` agent in parallel. Fix blockers and verify again, at most twice.
6. **Finish.** Review the slice diff likewise using `status` `review.lenses` or last verify's (Codex inline, one lens at a time). Commit fixes and records naming slice intent or files via last task's `verify` (no attempt charged). Run ktb-learn after retries or stops. Show `digest` `text` with `peek: true`.

Never skip verify, never commit by hand or edit records (supersede). Between tasks merge via `git merge --no-commit BRANCH`, resolve conflicts, then `verify {task: "merge", commit: true}`. Report tasks, commits and why any paused in 8 lines max.
