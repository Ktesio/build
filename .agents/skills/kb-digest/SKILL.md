---
name: kb-digest
description: "Show the one Ktesio Build screen - what was built, assumptions to settle, drift, open questions and cost by tier - and settle assumptions. Use after a build, at the start of a day, or when the user asks what happened."
---

# kb-digest

1. Call `digest` (CLI: `ktesio digest --json`). Show its `text` exactly as given; add nothing above it.
2. If `waiting` lists assumptions, put the ones with the highest `used`/`leash` (at most 3) in one message: id, title, commits built on it, and the choice accept or reject. The person replies per id.
3. Settle each answer:
   - accept: `digest {accept: "<asm-id>", note}` (CLI: `ktesio accept <id> --note T`). It becomes a decision.
   - reject: ask once whether to revert the commits built on it. Then `digest {reject: "<asm-id>", note, revert}` (CLI: `ktesio reject <id> --note T [--revert]`). The note says why it was wrong; it becomes a decision so the mistake is not repeated. Without revert, list the commits it returns.
4. Drift lines: offer kb-check. Open questions: offer to answer them now.

Cost lines marked estimates are estimates; say so if asked. Reply after settling in at most 4 lines.
