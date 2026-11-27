## Ktesio Build

This repo runs on Ktesio Build. Use its skills and tools for all work here:

- Code changes (features, fixes, refactors): the `kb-build` skill. Edit outside it only when the user asks for a one-off edit.
- Context: start from the ktesio `status` and `pack` tools, not broad repo reads (no MCP: `ktesio <tool> --json`).
- Decisions: `recall` before deciding again, `record` what you decide.
- `kb-shape` for a new product or big feature, `kb-sync` after a pull or branch switch, `kb-help` when unsure.
- Don't run other workflow frameworks (BMAD, SpecKit) here; `kb-migrate` imports them.
