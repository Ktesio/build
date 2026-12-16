+++
id = "dec-38nxfa"
kind = "decision"
title = "A bad or over-long MCP line gets an error reply; only the end of stdin ends the session"
created = "2026-12-16"
links = ["implements:int-755psf", "touches:dec-10ynjm"]
paths = ["crates/ktesio-mcp/src/lib.rs"]
tags = ["mcp"]
subject = "mcp-stdin"
+++

The MCP reader takes stdin as bytes. A line that does not parse, bad UTF-8 included, gets -32700; one over 8 MiB gets -32600 and the rest of it is read past, never kept. Both replies have a null id: the request id was not read. Only the end of stdin (or a failed read, after which nothing can come) hangs up and kills a running check, because a client that sent one bad byte is still there. 8 MiB is far over any real `plan` or `record` call and bounds what one line can make the server hold. Not chosen: finding the id inside a line too long to parse, or ending the session with a message.
