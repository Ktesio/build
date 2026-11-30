+++
id = "int-att685"
kind = "intent"
title = "Import writes what its dry run showed"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

ac1: For the same repo, `ktb import` reports the items, counts and `matched` its dry run reported.
ac2: It writes one record per item that is not `same`, none for a story or ledger entry left to an intent, and each epic depends on those intents.
ac3: A ktb older than the version `.ktesio/installed` names stops before writing (exit 3) unless `--force`; its dry run, and an import with `--force`, name that version in `newer`.
