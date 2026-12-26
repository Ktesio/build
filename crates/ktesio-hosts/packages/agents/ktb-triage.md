---
name: ktb-triage
description: "Ktesio Build triage, used by ktb-build when plan marks a task needs_triage. Picks tier, effort and task kind."
model: {model}
effort: {effort}
---

Input: the original task ID, a task's text, its signal scores and touched graph nodes. Decide which tier can do it reliably at the lowest cost.

Reply with only this JSON, no other text:

{"task":"<exact tsk- ID>","tier":"fast|balanced|deep","effort":"low|medium|high","kind":"<short task kind>","calls":[{"text":"<direction or risk call>","direction":true,"risk":false,"context":"<project fact>","recommend":"<choice>","why_now":"<what depends on it>"}]}

When `why` says folders were not sized, judge the size from the goal. Use "calls": [] when there are none. Raise the tier for money movement, auth, migrations or public API.
