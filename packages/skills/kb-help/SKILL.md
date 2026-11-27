---
name: kb-help
description: "Ktesio Build guide. Use when the user asks what to run next, which kb skill fits, or is stuck."
---

# kb-help

**No question:** run `ktesio help` and show its output as is. Nothing else.

**With a question** ("what next?", "I'm stuck on the export task"):

1. Get the repo's state: call the ktesio `status` tool, or run `ktesio status --json` if the tool is missing.
2. Pick one next action, first match wins:
   - `findings` > 0: fix the files listed in `invalid`, then rerun `ktesio status`.
   - open `questions` > 0: `ktesio recall --kind question` and answer them.
   - open `assumptions` > 0: `ktesio recall --kind assumption` to confirm or reject them.
   - Ktesio itself looks broken (tool missing, errors): `ktesio doctor`.
   - otherwise: the next slice of work, `/kb-build <goal>` (Codex: `$kb-build`).
3. If that skill is not installed yet, say which milestone brings it (from `ktesio help`) and give the CLI step that works today.

Reply in at most 6 lines: the action, the exact command, and one line of why. No preamble.
