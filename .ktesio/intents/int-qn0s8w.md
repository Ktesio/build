+++
id = "int-qn0s8w"
kind = "intent"
title = "A repo defines its own intent statuses and ktb moves intents through them"
created = "2026-12-04"
tags = ["status"]
ref = "#203"
+++

A repo lists its intent statuses in `[[status]]` tables of `ktesio.toml` (name, label, description, aliases, the `done`, `active` and `next` flags, and `on` moves over events ktb sees). With none, the built-in open, in-progress, on-hold and done apply and nothing changes. Issue #203.

ac1: With no `[[status]]`, replies and `next` match today's on the existing fixtures, and `verify --commit` writes no restate record.
ac2: `--state review` writes `status-review`. An undefined word is refused with the list. `--supersedes` with a restated id resolves to the live intent.
ac3: `next` never offers a `next = false` intent, resumes an `active` one before a no-flag one, never offers a built intent, and lets the dependents of a `done` intent start.
ac4: With heronis' statuses, `plan` for a ready-for-dev intent moves it to in-progress, and the slice's first task commit contains that record.
ac5: The `verify --commit` that cites an in-progress intent's last check moves it to review in the same commit, with `moved-by-ktb` and its `Moved:` line.
ac6: An intent a person moved back to in-progress after its checks were cited stays there through later `verify --commit` and `sync` runs.
ac7: `sync` after a hand commit that cites the last check writes the move. A second `sync` writes nothing.
ac8: A table with an unknown event, an undefined `to`, a cycle, or a move from `done` to not-done is refused, naming the status.
ac9: `status --json` lists statuses with flags, `on`, `count` and `built`; `digest` shows the Statuses and Moves tables.
ac10: A re-import keeps a ktb move while the document's word is unchanged.
ac11: Import maps by name or alias and lists unmatched words. A first BMAD import proposes the legend's five statuses.
ac12: `--map-status` writes nothing without `--write` and restates exactly the listed intents with it.
ac13: In repos with `[[status]]`, `check` warns on undefined tags and on a built intent in a no-flag status; with none it says nothing new.
ac14: A `[[status]]` table with a bad name, a dropped word as a name, a done status that is also active or held, or a word two statuses claim is refused, naming the status.
ac15: `status --json` lists statuses with flags, `count` and `built`, the undefined words and the untagged count; `digest` shows the Statuses table.
