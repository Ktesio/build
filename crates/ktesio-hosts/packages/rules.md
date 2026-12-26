## Ktesio Build

Use `ktb-workflow` first for all work. Controlled writes only.

- Code changes: the `ktb-build` skill. Exceptions need a reason and explicit approval.
- Context: start from the ktesio `status` (its `next` says what to do) and `pack` tools, not broad repo reads (no MCP: `ktb <tool> --json`).
- Decisions: `recall` before deciding again, `record` what you decide.
- `ktb-shape` for a new product, big feature or broad goal (a release), `ktb-sync` after a pull or branch switch, `ktb-help` when unsure.
- Don't run other workflow frameworks (BMAD, SpecKit) here; `ktb-migrate` imports them.
