+++
id = "dec-k2q99f"
kind = "decision"
title = "An outlived ktb mcp says so on every reply and refuses writes, unless only the committed stamp is newer"
created = "2026-12-16"
links = ["implements:int-755psf", "implements:int-t2jm62", "touches:dec-f2e1kb"]
supersedes = ["dec-kvfp8j"]
paths = ["crates/ktesio-mcp/src/outlived.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["mcp"]
subject = "outlived-server"
+++

A host starts `ktb mcp` once and keeps that process, and the instructions it sent at `initialize`, for the whole session. After an update it went on with old rules, old record and config parsing and an old index format. Only `status` could say so, and only once `ktb init` had moved the stamp.

Every tool call now compares the server's version with three things, and only a newer, well-formed version counts:
- `meta.ktb` in the cache: a newer ktb wrote this index.
- The server's own binary and the first `ktb`s on PATH, by stat. When one changed they are asked `--version`, once. They are also asked when the repo first names a newer ktb, because mise and Homebrew install beside the old binary and a mise shim never changes.
- `.ktesio/installed`.

Then every reply carries a note with both versions and the cure, as a content item after the tool's JSON, so a client that parses the first item is safe. It goes away when its cause does.

Writes (record, plan, verify, sync, digest without peek) return isError when a newer ktb is installed here or wrote the index: a restart, or `ktb update` and a restart, cures it. A newer `.ktesio/installed` alone only adds the note, which says `ktb update` first. That file is committed, so it proves nothing about this machine: a restart may start the same version, a teammate on a pinned version would lose every write over MCP while the same ktb on the command line still writes, and any clone could switch the tools off. What an older ktb writes stays valid for a newer one.

Still holds from dec-kvfp8j: `status` over MCP keeps its `skills` text with both versions, the update and the restart, and the command line keeps its `ktb update` wording, since there the running binary is the one on PATH. Not chosen, as before: sending the instructions again (MCP sends them once), or exiting (the host would show a failed connection with no reason). Its "no note on every reply" is dropped: agents work on for hours after the one `status`.

Cost: 17-19 µs a call, release build on a loaded Mac.
