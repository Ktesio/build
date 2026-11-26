+++
id = "dec-06c2yb"
kind = "decision"
title = "Hand-rolled synchronous MCP server, not rmcp"
created = "2026-11-26"
+++

The plan named rmcp. M0 needs only initialize, ping, tools/list and tools/call over stdio, so ktesio-mcp is ~150 lines of newline-delimited JSON-RPC with no async runtime. That keeps the binary near 1 MB and cold start near 1 ms. Revisit if we need HTTP transport, resources or sampling.
