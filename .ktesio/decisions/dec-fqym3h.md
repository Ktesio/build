+++
id = "dec-fqym3h"
kind = "decision"
title = "read, not run"
created = "2026-12-09"
links = ["depends_on:int-czntxr"]
supersedes = ["asm-m7m8nr"]
paths = ["crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/tests/slice.rs", "crates/ktesio-guard/src/lib.rs", "crates/ktesio-guard/src/vet.rs"]
tags = ["guard", "migrate", "naming", "release", "run", "verify"]
+++

vet.rs reads checks with sh -n and never runs them

Vet a check at plan time by reading it (sh -n plus its words) instead of running it once

Assumed: read, not run
