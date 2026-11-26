+++
id = "dec-h1f0kh"
kind = "decision"
title = "Codex tiers leave the model to Codex; ktesio tools pre-approved"
created = "2026-11-26"
+++

ktesio.toml is committed, so init writes model = "default" for Codex tiers and tiers differ by effort only; a machine's own model name never lands in git. Pin a model per tier in ktesio.toml if wanted. The .codex/config.toml entry sets default_tools_approval_mode = "approve", because codex exec runs with approval policy never and refuses unapproved MCP calls; Ktesio's tools only read records or write inside .ktesio/. Found while verifying M0 on Codex 0.160.0.
