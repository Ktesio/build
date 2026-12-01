+++
id = "int-tj5tjn"
kind = "intent"
title = "plan names the record command for a free-text intent"
created = "2026-12-01"
links = ["depends_on:int-4yanya"]
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["plan"]
+++

An agent planning a quick fix wrote its goal in the plan's `intent` field: `{"intent":"fix the docs for retention",...}`. Plan refused it as "unknown intent fix the docs for retention", and the agent had to work out the `ktb record intent` step from a bare hint (issue #140).
ac1: when `intent` is free text rather than a record id, plan's refusal names a ready-to-paste `ktb record intent --title '<text>'` command, with the text quoted for a POSIX shell (a `'` inside it survives) and stdin closed, so the command finishes in an agent's shell; then plan with the id it prints.
ac2: the same refusal comes back over MCP, as the plan tool's error text.
ac3: an id-shaped intent that no record has (`int-zzzzzz`) keeps the old message, with no command to record it.
