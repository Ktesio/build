+++
id = "dec-10ynjm"
kind = "decision"
title = "Hand-rolled synchronous MCP server with one verify worker thread"
created = "2026-12-13"
links = ["implements:int-r8rhdc"]
supersedes = ["dec-06c2yb"]
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/signal.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["mcp", "verify"]
+++

ktesio-mcp stays a hand-rolled, synchronous server of newline-delimited JSON-RPC over stdio, not rmcp: the protocol surface is small (initialize, ping, tools/list, tools/call, notifications), and no async runtime keeps the binary small and cold start in single-digit milliseconds. Revisit if we need HTTP transport, resources or sampling.

What changes: a `verify` request runs on one worker thread, started at the first verify and kept for the session, with its own `Server` and so its own `Store` connection (a SQLite connection is not shared across threads), its own parsed records and its own `ktesio.toml` reload. The reader thread answers everything else at once: initialize, ping, tools/list, and the read tools status, recall, pack, check, plus sync, which takes the index's own lock as a second `ktb` process would. One verify at a time: a verify sent while one is pending gets a "verify already running" tool error. The write tools plan, record and digest go to the worker's queue while it holds any request, so they run after the verify in arrival order and each reply carries its own id; with the worker idle they run on the reader thread. A JSON-RPC batch waits for the worker to drain, then runs in order on the reader thread as before. Every message goes to stdout as one buffer under the stdout lock, so lines from the two threads never interleave. The roots question (dec-vxkdat) and the session notes are settled on the reader thread when a request arrives and go with the job.

Cancellation: `notifications/cancelled` whose requestId equals the pending verify's id sets `signal::cancel`, a flag beside C1's stored process group (dec-ncqyzv), and SIGKILLs that group. `run_cmd` checks the flag before it starts a check and in its wait loop, so the verify stops at the running or next check and replies with a cancelled tool error, recording no outcome, as an interrupted check under `ktb run` does. A cancel for a verify still queued answers it as cancelled without running it. A verify past its checks (committing) finishes and replies as usual: MCP lets a server ignore a cancel it cannot honour. The flag is cleared, under the same mutex as the pending id, when a verify starts and ends, so it never reaches another one. Stdin EOF still kills a running check through `hang_up` and exits 129; otherwise the server waits for the worker to finish queued requests before it exits. Cached records (dec-0cr82d, dec-8sgkq6) stay right across threads: a record the worker writes changes its kind's listing, which the reader's next call sees.

Islam's decision (2026-12-12): build the worker thread now. Not chosen: an async runtime, a thread per request, concurrent verifies.
