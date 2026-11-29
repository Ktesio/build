+++
id = "int-t2jm62"
kind = "intent"
title = "A ktb mcp process older than the repo skills says to restart"
created = "2026-11-29"
paths = ["crates/ktesio-mcp/src/lib.rs"]
tags = ["mcp"]
+++

ac1: when `.ktesio/installed` is from a newer ktb than the running `ktb mcp` process, `status` over MCP names both versions and says to run `ktb update` if the `ktb` on PATH is older too, then to restart the session.
ac2: `ktb status` on the command line keeps its `ktb update` wording.
