---
name: kb-migrate
description: "Move a repo that uses BMAD or SpecKit over to Ktesio Build records, keeping every spec, story, PRD, architecture note and clarification. Use when the user wants to switch frameworks or import existing specs."
---

# kb-migrate

Import is Rust only and costs no model tokens. It never deletes documents.

1. Preview: `ktesio import --dry-run --json` (add `--from bmad` or `--from speckit` if detection picks wrong). Summarise `counts` in one line and list `scaffolding` (framework agents, commands and templates).
2. Run: `ktesio import --json`. Specs, PRDs, epics and stories become intents with `acN:` acceptance checks; architecture, ADRs, plans, research and the constitution become decisions; answered clarifications become decisions and open ones questions; API contracts become contracts. Each keeps a `source` link, so running it again skips what is there and supersedes what changed.
3. Check: `ktesio check --json`. Contradictions between imported decisions are normal; resolve them with kb-check.
4. Spot-check the two most important intents with `ktesio recall <id> --full`. If an intent lost its acceptance checks, supersede it with the checks written out.
5. Cleanup is optional and removes only scaffolding, never specs or docs: ask the person first, then `ktesio import --cleanup --json`.

Reply in at most 6 lines: counts by kind, questions created, check result, and the next step `/kb-build <intent id>`.
