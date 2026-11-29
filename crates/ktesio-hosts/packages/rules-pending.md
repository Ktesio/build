## Ktesio Build

Ktesio Build is installed, but this repo's {framework} block in {file} stays in charge until `ktb-migrate` finishes:

- Plan, build and review the {framework} way until then; where the two blocks disagree, the {framework} block wins.
- To switch, run `ktb-migrate`: it imports the {framework} documents, and its cleanup removes that block and rewrites this one.
- The ktesio `status`, `pack` and `recall` tools work alongside it (no MCP: `ktb <tool> --json`).
