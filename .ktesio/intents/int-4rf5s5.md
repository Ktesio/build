+++
id = "int-4rf5s5"
kind = "intent"
title = "plan sizes a task by its file count, and dependents count for interface changes"
created = "2026-12-01"
paths = ["crates/ktesio-guard/src/route.rs"]
tags = ["guard"]
+++

A small fix named three long files in a mature crate and `plan` sent it to `deep` with a triage round: `large: 3 files, 7098 lines` counted the whole length of the files, `wide blast radius: 157 dependent modules` scored modules that use the files though the fix changed nothing they call, and `new task kind here` read as if the repo had never done a feature.
ac1: a task's size comes from how many files it changes: `large` needs 6 files, and the length of the files alone makes a task no more than `medium`, from 3,000 lines.
ac2: modules that use the touched files raise the score only for a `refactor`, `rename` or `migration` task, or one tagged `public-api` or `schema` (by `[guard] risk` or a record covering its files); for another kind `why` gives their count and says it was not scored.
ac3: with no outcomes for the task's kind in this checkout or in teammates' shared counts, `why` says no outcomes of that kind are recorded yet, not that the kind is new to the repo.
ac4: the reported shape (a `feature` over three named files of about 7,000 lines with more than 12 dependent modules) routes to `balanced`, still asking triage as any score of 1 does, and the same files as a `refactor` keep the dependents in the score.
