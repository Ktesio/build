+++
id = "dec-zf85an"
kind = "decision"
title = "intents tagged deferred"
created = "2026-12-09"
supersedes = ["asm-smmrex"]
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/tests/cli.rs"]
tags = ["migrate", "naming", "release"]
+++

import.rs writes deferred-work entries as intents tagged deferred

BMAD deferred-work entries become intents tagged deferred (status-open, or status-done when struck through or closed), not questions, so hundreds of entries do not flood the digest's open questions

Assumed: intents tagged deferred
