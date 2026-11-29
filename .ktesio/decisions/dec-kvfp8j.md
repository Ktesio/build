+++
id = "dec-kvfp8j"
kind = "decision"
title = "A server that outlived an upgrade says so in status"
created = "2026-11-29"
links = ["implements:int-t2jm62"]
paths = ["crates/ktesio-mcp/src/lib.rs"]
tags = ["mcp"]
subject = "outlived-server"
+++

A host starts `ktb mcp` once and keeps that process, and the instructions it sent at `initialize`, for the whole session. A report of stale instructions ("...stays in charge until kb-migrate finishes", the 0.0.3 text) came from such a session: ktb had been updated and the repo migrated, but the session still talked to the 0.0.3 server. 0.0.5 already words the pending instructions so they stay true and adds a note to tool replies once the framework block goes (int-0sv1ab, the SWITCHED text); neither can reach a server from an older binary.

What a server can do is notice it is the old one: `.ktesio/installed` names the ktb that wrote the repo's skills. When that is newer than the server, `status` over MCP now names both versions, says to run `ktb update` if the ktb on PATH is older too (a teammate's newer ktb wrote the files), and then to restart the session. Before, it said only "Run `ktb update`", which does nothing for a session whose binary on PATH is already new. The command line keeps the `ktb update` wording: there the running binary is the one on PATH.

Not chosen: re-sending instructions (MCP sends them once), a note on every tool reply (status is called first in every session and already carries `skills`), or having the server exit when it sees a newer stamp (the host would show a failed server with no reason).
