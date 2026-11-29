+++
id = "asm-xepm65"
kind = "assumption"
title = "one history decision per dropped document"
created = "2026-11-29"
links = ["depends_on:int-0sv1ab"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-model/src/util.rs", "crates/ktesio-verify/src/check.rs"]
tags = ["migrate", "naming", "records", "release"]
confidence = 0.8
leash = 50
+++

A dropped document's records, its intent included, are superseded by one decision tagged history instead of a new record state

Assumed: one history decision per dropped document
