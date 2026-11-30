+++
id = "dec-saaj49"
kind = "decision"
title = "A ledger entry already recorded is left to its intent"
created = "2026-11-30"
links = ["implements:int-818dyr", "depends_on:dec-tt4tnh"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import", "unattended"]
+++

A ledger entry is left to a live intent with no `source` when that intent names the ledger (`ref` or body) and holds the entry's bold lead or first line, of at least four words, in its title or body; the reply lists it in `matched`, as an epics story is. Exactly one intent per entry and one entry per intent, else it is imported as before: a missed copy can be retired, a wrong match hides an entry. Line numbers are not read, since the ledger shifts.
