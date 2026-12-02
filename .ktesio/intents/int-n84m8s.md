+++
id = "int-n84m8s"
kind = "intent"
title = "Import keys ledger entries by what they say and hashes them whole"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A deferred-work ledger was keyed by each entry's first 37 characters, so entries that open alike (`source_spec: …`) were told apart by position: one section inserted mid-ledger read as 23 changed and 2 new entries. Bodies were cut at 600 bytes and hashed after the cut, so a status line added to a long entry read as the same. Each body also said `Deferred from: Deferred from:` under a `## Deferred from:` section, and an entry resolved only in part was read as done. (#147, #149, #151, #156)

ac1: a ledger entry keeps its source location when entries or sections are inserted, moved or removed around it; an inserted entry reads as new and the rest as the same.
ac2: an entry's hash reads all of its text, so a line added anywhere in it, past 600 bytes too, makes it changed; its record keeps the entry whole up to 1,800 bytes, else its head and its tail.
ac3: an entry's record says its `Deferred from:` label once.
ac4: records an older import keyed by position are found by their content: one that reads as before stays the same under its id, one that changed or that the old cut could hide is superseded once, and none is duplicated or left stale.
ac5: a `CLOSED`, `RESOLVED` or `LANDED` mark whose own sentence keeps part of the entry open (`stays open for`, `remains open`, `still open`) leaves the entry open.
