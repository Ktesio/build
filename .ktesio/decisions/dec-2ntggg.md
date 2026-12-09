+++
id = "dec-2ntggg"
kind = "decision"
title = "full only"
created = "2026-12-09"
supersedes = ["asm-4nmpjn"]
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/tests/cli.rs"]
tags = ["migrate", "naming", "release"]
+++

import.rs still links only full supersession

ADR supersede links only for full supersession (Status: Superseded by N, or a Supersedes line with no qualifier); partial ones stay as text

Assumed: full only
