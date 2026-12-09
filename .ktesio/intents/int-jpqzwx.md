+++
id = "int-jpqzwx"
kind = "intent"
title = "Re-import leaves documents superseded by hand as they are"
created = "2026-12-09"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

Re-importing a document whose records a hand-written record superseded leaves it alone (Ktesio/build#235).

ac1: An imported record that a hand-written record tagged `history` superseded, with the same source hash, comes back `same` from a re-import, not `changed` with empty `changes`.
ac2: A document whose imported intent a hand-written record superseded writes no new part intents and no new `Dropped:` decision when the importer now cuts it into parts: every item is `same`.
ac3: A live imported intent that a re-import cuts into parts comes back `changed`, naming the intent it replaces in `old`.
ac4: A hand-written intent still pursued (not done) is not settled: a `Dropped:` decision is still written over it when its document is marked dropped, and an epic a hand record superseded still gets the new stories of its epics file.
