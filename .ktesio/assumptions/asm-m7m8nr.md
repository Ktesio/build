+++
id = "asm-m7m8nr"
kind = "assumption"
title = "read, not run"
created = "2026-11-29"
links = ["depends_on:int-czntxr"]
paths = ["crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/tests/slice.rs", "crates/ktesio-guard/src/lib.rs", "crates/ktesio-guard/src/vet.rs"]
tags = ["guard", "migrate", "naming", "release", "run", "verify"]
confidence = 0.75
leash = 50
+++

Vet a check at plan time by reading it (sh -n plus its words) instead of running it once

Assumed: read, not run
