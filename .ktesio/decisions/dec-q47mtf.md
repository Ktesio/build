+++
id = "dec-q47mtf"
kind = "decision"
title = "CLI command in the skill"
created = "2026-12-19"
links = ["depends_on:int-smtjxz"]
supersedes = ["asm-ckc4d2"]
paths = ["crates/ktesio-cli/tests/pivot_skill.rs", "crates/ktesio-hosts/packages/skills/ktb-pivot/SKILL.md", "crates/ktesio-hosts/src/install.rs"]
tags = ["hosts", "import", "init", "mcp", "migrate", "naming", "public-api", "release", "skills", "test", "unattended", "update", "verify"]
+++

At 49bf4b7e the MCP plan schema has close but no revert parameter. All three pivot_skill checks passed for the CLI recipe and its installation.

The skill tells the host to run the revert as a CLI command (`ktb plan --close S --revert SHA`) after the person names commits, since the MCP plan schema has no revert field

Assumed: CLI command in the skill
