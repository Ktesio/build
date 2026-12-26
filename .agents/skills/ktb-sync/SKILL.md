---
name: ktb-sync
description: "Update the Ktesio Build index after edits, a pull or a branch switch. Use when the user asks to sync, or context packs look stale."
---

# ktb-sync

Follow `ktb-workflow` for current scope, grouped questions, controlled writes and tracker reconciliation.

1. Call the ktesio `sync` tool, or run `ktb sync --json` if the tool is missing. It costs no model tokens: only changed files are parsed.
2. Read the reply:
   - `affected`: records whose `paths` cover code that just changed. List their ids in one line and offer `ktb recall <ids> --full` to review them. If one no longer matches the code, supersede it with `record` (never edit the old file).
   - `embeddings` starting with `off`: search falls back to full text plus graph walks. `ktb doctor` says why; `ktb sync` fetches the model once when online.
   - `moved`: intents a commit ktb did not make moved to a new status; name them.
   - `warning`: what sync could not do (git kept the index as it was, moves not made or not marked). Say it in one line with the fix it names, and do that fix or ask when it is the user's to make.
3. Use `full: true` (`ktb sync --full`) only when the index looks wrong; a normal sync is incremental.

Reply in at most 4 lines: files changed, affected ids, embeddings state, any move or warning. No preamble.
