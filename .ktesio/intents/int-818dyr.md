+++
id = "int-818dyr"
kind = "intent"
title = "Ledger entries a person recorded are not imported twice"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-model/src/util.rs"]
tags = ["import"]
+++

Since bold-led ledger paragraphs are read, a re-import adds a second open intent for each one a person already recorded, and an entry marked `APPLIED` or `not deferred` arrives open.
ac1: a deferred entry a live intent with no `source` stands for (its `ref` or body names the ledger, and its title or body holds the entry's bold lead or first line) is not imported and is listed in `matched`, a dry run too.
ac2: no match on a short lead, on an intent naming another file, or when two intents could stand for one entry.
ac3: `APPLIED` in capitals and `not deferred` set off as a phrase close an entry; a sentence that only uses the words does not.
