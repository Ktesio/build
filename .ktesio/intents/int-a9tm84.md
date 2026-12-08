+++
id = "int-a9tm84"
kind = "intent"
title = "pack takes a planned task id: its goal, paths, intent and checks"
created = "2026-12-08"
paths = ["crates/ktesio-context/src/lib.rs"]
tags = ["pack"]
+++

The ktb-build skill packs a planned task by its id and tier, but `pack` only knew record ids: a `tsk-` id was searched as free text. The pack then held none of the task's goal, paths, intent or acceptance checks, and filled the deep budget with unrelated records and code until the host refused the reply as too big (#230).

Out of scope: how big a reply a host accepts; what `ktb run` packs for its headless prompt.

ac1: `pack` with a planned task id puts the task's goal, paths, check, intent and the text of its acceptance checks under Task, and the task's paths are the code in scope.
ac2: the task's intent, the records the intent links to and the task's assumptions are among the pack's records.
ac3: an unknown task id is refused with "unknown task", not packed as text.
ac4: a pack for a task id follows the task's current plan (an amended goal or paths) instead of a cached pack of the old one.
ac5: the reply's `tokens` is the estimate of the pack it returns and stays within the tier budget.
