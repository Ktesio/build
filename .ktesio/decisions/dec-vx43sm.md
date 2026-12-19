+++
id = "dec-vx43sm"
kind = "decision"
title = "Doctor reports host setup separately and update keeps init skip notes"
created = "2026-12-19"
links = ["implements:int-tp7b8n", "depends_on:dec-kjed14", "depends_on:dec-cgchap"]
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/update.rs"]
tags = ["doctor", "update", "hosts"]
+++

A successful global doctor check can coexist with a missing host executable, an untrusted project or declined tier profiles. Keep ok and exit codes global. Report ready per host from the local setup rows, including skills and MCP. Built-in limits such as estimated token usage apply even to a complete installation. Keep the individual rows so the operator can see the reason and fallback.

Keep update's repo.skipped count and add repo.skips with the paths and notes from init. A committed deletion, an entry requiring a manual edit and a user-level change have different remedies. Only the last warrants a consent hint. Leave host selection, restoration and user-level writes to init.
