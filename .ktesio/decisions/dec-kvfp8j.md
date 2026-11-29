+++
id = "dec-kvfp8j"
kind = "decision"
title = "A ktb mcp process older than the repo skills says so in status"
created = "2026-11-29"
links = ["implements:int-t2jm62"]
paths = ["crates/ktesio-mcp/src/lib.rs"]
tags = ["mcp"]
subject = "outlived-server"
+++

A host starts `ktb mcp` once and keeps that process, and the instructions it sent at `initialize`, for the whole session. A report of stale instructions ("...stays in charge until kb-migrate finishes", the 0.0.3 text) came from such a session: ktb had been updated and the repo migrated, but the session still talked to the 0.0.3 process. 0.0.5 already words the pending instructions so they stay true and adds a note to replies once the framework block goes (int-0sv1ab, the SWITCHED text); neither reaches a process started from an older binary.

What such a process can do is notice its age: `.ktesio/installed` names the ktb that last ran `ktb init` here. When that is newer than the process, `status` over MCP now names both versions, says to run `ktb update` if the ktb on PATH is older too (a teammate's newer ktb ran init), and then to restart the session. Before, it said only "Run `ktb update`", which does nothing for a session whose ktb on PATH is already new. The command line keeps the `ktb update` wording: there the running binary is the one on PATH.

Not chosen: re-sending instructions (MCP sends them once), a note on every reply (status is called first in every session and already carries `skills`), or exiting on a newer stamp (the host would show a failed connection with no reason).
