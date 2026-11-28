## Ktesio Build

Ktesio Build is installed, but this repo's {framework} block in this file stays in charge until `kb-migrate` finishes:

- Plan, build and review the {framework} way until then; where the two blocks disagree, the {framework} block wins.
- To switch, run `kb-migrate`: it imports the {framework} documents, then removes that block and reruns `ktb init`.
- The ktesio `status`, `pack` and `recall` tools work alongside it (no MCP: `ktb <tool> --json`).
