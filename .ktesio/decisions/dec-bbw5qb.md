+++
id = "dec-bbw5qb"
kind = "decision"
title = "Codex tier profiles are user-level files"
created = "2026-11-26"
+++

Codex 0.134+ reads --profile NAME from ~/.codex/NAME.config.toml and ignores profiles in project config. init writes kb-fast, kb-balanced and kb-deep there only with --yes or one interactive yes. The MCP entry goes in the project .codex/config.toml, which Codex loads only for trusted projects; doctor reports trust.
