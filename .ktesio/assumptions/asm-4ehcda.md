+++
id = "asm-4ehcda"
kind = "assumption"
title = "remove with --cleanup"
created = "2026-11-29"
links = ["depends_on:int-0sv1ab"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/init.rs", "crates/ktesio-cli/tests/cli.rs"]
tags = ["mcp", "migrate", "naming", "release"]
confidence = 0.85
leash = 50
+++

--cleanup itself is the consent to delete the framework's rules block between its markers; no extra flag

Assumed: remove with --cleanup
