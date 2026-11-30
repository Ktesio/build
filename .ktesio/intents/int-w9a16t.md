+++
id = "int-w9a16t"
kind = "intent"
title = "A done deferred entry stays closed on re-import"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-verify/src/check.rs"]
tags = ["import", "check"]
+++

A re-import superseded deferred entries already closed as done with a `status-dropped` copy and its history record, and `check` warned `dropped` about such done intents.
ac1: `check` gives no `dropped` finding, by title or tag, for an intent that is done (tagged `status-done`, or done by cited checks); an open one still gets it.
ac2: when its deferred entry is marked given up, import writes no dropped copy of a live intent that is done or dropped (`same` in a dry run), and a history record only over an open one tagged dropped; an open one is still superseded.
