+++
id = "dec-3h9w25"
kind = "decision"
title = "Check the full JSON MCP launch before reporting host readiness"
created = "2026-12-19"
links = ["implements:int-tp7b8n", "depends_on:dec-vx43sm", "depends_on:dec-t650pa"]
paths = ["crates/ktesio-cli/src/doctor.rs"]
tags = ["doctor", "hosts"]
+++

Claude Code and Copilot share .mcp.json and ZCode reads .agents/mcp.json. The executable alone cannot distinguish ktb status from ktb mcp. Doctor requires the exact MCP arguments, a compatible local stdio entry and no server disablement on both paths. Restrictions on individual tools can stay.

Suggest init for stale or missing arguments. Invalid launch fields and transport conflicts need a manual fix. Keep the CLI fallback for a disabled server because refresh preserves that choice. Only the host row changes.
