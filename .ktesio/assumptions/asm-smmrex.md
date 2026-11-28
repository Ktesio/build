+++
id = "asm-smmrex"
kind = "assumption"
title = "intents tagged deferred"
created = "2026-11-28"
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/tests/cli.rs"]
tags = ["migrate", "naming", "release"]
confidence = 0.75
leash = 50
+++

BMAD deferred-work entries become intents tagged deferred (status-open, or status-done when struck through or closed), not questions, so hundreds of entries do not flood the digest's open questions

Assumed: intents tagged deferred
