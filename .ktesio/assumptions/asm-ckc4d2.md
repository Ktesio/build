+++
id = "asm-ckc4d2"
kind = "assumption"
title = "CLI command in the skill"
created = "2026-12-11"
links = ["depends_on:int-smtjxz"]
paths = ["crates/ktesio-cli/tests/pivot_skill.rs", "crates/ktesio-hosts/packages/skills/ktb-pivot/SKILL.md", "crates/ktesio-hosts/src/install.rs"]
tags = ["hosts", "import", "init", "mcp", "migrate", "naming", "public-api", "release", "skills", "test", "unattended", "update", "verify"]
confidence = 0.9
leash = 2
+++

The skill tells the host to run the revert as a CLI command (`ktb plan --close S --revert SHA`) after the person names commits, since the MCP plan schema has no revert field

Assumed: CLI command in the skill
