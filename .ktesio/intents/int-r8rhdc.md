+++
id = "int-r8rhdc"
kind = "intent"
title = "MCP verify on a worker thread, with cancellation"
created = "2026-12-13"
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/signal.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["mcp", "verify"]
+++

`ktb mcp` handles one request at a time, so a verify whose checks take minutes blocks every other tool call in the session, and a client's `notifications/cancelled` is ignored: the check runs on until it ends. For agents and people who drive Ktesio Build over MCP and want status, pack or recall answers while a long verify runs, or want to stop one.

Out of scope: an async runtime, more than one worker thread, concurrent verifies, cancelling calls other than verify, a tool schema change.

ac1: while a verify's check runs, `pack` and `status` sent after it get their replies before the verify's reply.
ac2: a second verify sent while one runs gets a "verify already running" error reply at once, and the first verify still replies.
ac3: write tools (plan, record, digest) sent during a verify run after it in arrival order, so their replies come after the verify's and carry their own ids; read tools (status, recall, pack, check) answer at once.
ac4: `notifications/cancelled` naming the running verify's request id ends the check's process group within 1 s and the verify replies with a cancelled error.
ac5: replies from the reader and the worker thread never interleave on stdout: every line is one whole JSON-RPC message.
