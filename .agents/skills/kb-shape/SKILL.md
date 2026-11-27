---
name: kb-shape
description: "Shape a new product or a big feature into Ktesio Build intents with acceptance checks, plus the decisions it rests on. Use before kb-build when the work is more than one slice or the scope is unclear."
---

# kb-shape

Goal: a few intents a builder can verify, not a long document. Spend tokens on choices, not prose.

1. Reuse first: call `recall` with `text` set to the idea (CLI: `ktesio recall --text "<idea>" --json`). Read the hits; never re-decide what an active decision already settles.
2. Find the choices that change scope or user-facing behaviour, or are hard to undo (data model, public API, money, auth, new dependencies). Answer the rest yourself.
3. Ask at most 3 of them, in one message, each with 2 to 4 lettered options and your recommendation. The person replies with letters, or "ok" for all recommendations. Do not ask twice.
4. Write records with the `record` tool (CLI: `ktesio record <kind> --title T < body`):
   - One **intent** per outcome a user can see. Title: the outcome. Body: one paragraph of why and who, an `Out of scope:` line, then one acceptance check per line as `ac1: <observable result>`. Keep checks testable: a test will cite `<intent-id>#ac1`.
   - One **decision** per settled choice, with `subject` (a short key like `money-type`), `paths` it governs, and `tags` (`money`, `auth`, `schema`, `public-api`, ...). A choice that replaces an old one uses `supersedes`.
   - Unanswered but not blocking: a **question**.
5. Order intents so the first is a walking skeleton: the thinnest end-to-end path.

Reply in at most 6 lines: intent ids with titles, decision ids, open questions, and the next step `/kb-build <first intent id>` (Codex: `$kb-build`).
