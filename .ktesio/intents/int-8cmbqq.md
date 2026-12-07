+++
id = "int-8cmbqq"
kind = "intent"
title = "A ktb older than the repo says so instead of a bare unknown-field error"
created = "2026-12-07"
paths = ["crates/ktesio-model/src/config.rs"]
tags = ["config"]
ref = "#217"
+++

A ktb older than the repo's (a stale global install, often the one an MCP server was started with) refuses a `ktesio.toml` holding a table it doesn't know, and today it only says "ktesio.toml: unknown field `check`". The person or agent can't tell the cause or the cure. Issue #217.

Out of scope: tolerating unknown tables (an older ktb must still refuse config it can't read, per dec-24wx6z); changing what old releases already print.

ac1: When `ktesio.toml` fails to load on an unknown field and `.ktesio/installed` names a newer ktb than this one, every command and MCP tool fails with a message naming both versions and the cure: update ktb and restart the session's MCP server.
ac2: When the stamp names this ktb or an older one, or there is no stamp, an unknown field is reported as today.
ac3: The MCP server's reply for that error is the same message, so an agent sees the versions.
