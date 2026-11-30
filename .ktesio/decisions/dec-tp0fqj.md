+++
id = "dec-tp0fqj"
kind = "decision"
title = "Done counts as closed for given-up marks"
created = "2026-11-30"
links = ["implements:int-w9a16t", "depends_on:dec-gek0p5"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-verify/src/check.rs"]
tags = ["import", "unattended"]
+++

An intent that is done (tagged `status-done`, or done by cited checks, by `done_intents`) is closed: `check` gives it no `dropped` finding, and import leaves a done deferred entry its ledger marks given up as it is, with no history record. A live one tagged dropped gets only the history record. Not chosen: relabelling done work as history.
