+++
id = "asm-prrcb3"
kind = "assumption"
title = "pending block"
created = "2026-11-28"
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/init.rs", "crates/ktesio-hosts/packages/rules-pending.md", "crates/ktesio-hosts/src/install.rs", "crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/lib.rs"]
tags = ["mcp", "migrate", "naming", "release"]
confidence = 0.8
leash = 2
+++

With a BMAD or SpecKit context block in AGENTS.md, init writes a migration-pending Ktesio Build block that defers to it, and the MCP instructions defer too

Assumed: pending block
