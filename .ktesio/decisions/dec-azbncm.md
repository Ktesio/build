+++
id = "dec-azbncm"
kind = "decision"
title = "Hand-rolled synchronous MCP server with one worker thread for verify and sync"
created = "2026-12-16"
links = ["implements:int-6215cs", "implements:int-r8rhdc"]
supersedes = ["dec-10ynjm"]
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/signal.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["mcp", "verify"]
+++

ktesio-mcp stays a hand-rolled, synchronous server of newline-delimited JSON-RPC over stdio, not rmcp: the protocol surface it needs is small, and no async runtime keeps the binary small and cold start in single-digit milliseconds. Revisit if we need HTTP transport, resources or sampling.

A `verify` or a `sync` request runs on one worker thread, started at the first of them and kept for the session, with its own `Server` and so its own `Store` connection (a SQLite connection is not shared across threads), its own parsed records and its own `ktesio.toml` reload. The reader thread answers everything else at once: ping, status, recall, pack and check, whose own syncs take the index's lock as a second `ktb` process would. An explicit `sync` moved to the worker because it fetches a missing model with the full limits first, which takes minutes on a bad network, and on the reader thread that held up every tool and every cancel. One verify at a time: a verify sent while one is pending gets a "verify already running" error. Writes (plan, record, digest) go to the worker's queue while it holds any request, so they run after the verify or sync in arrival order and each reply carries its own id; with the worker idle they run on the reader thread. A sync sent while a verify runs waits for it too, and a verify sent during a sync waits for the sync. A JSON-RPC batch is routed member by member as single requests are, its cancels first; when a member goes to the worker the whole array is answered from there once it has run, so the reader thread never waits on a batch. Every message goes to stdout as one buffer under the stdout lock, so lines from the two threads never interleave. The roots question (dec-vxkdat) and the session notes are settled on the reader thread when a request arrives and go with the job.

Cancellation: `notifications/cancelled` whose requestId equals the pending verify's id sets `signal::cancel`, a flag beside the running check's stored process group (`signal::Running`, dec-ncqyzv), and SIGKILLs that group. `run_cmd` checks the flag before it starts a check and in its wait loop, so the verify stops at the running or next check and replies with a cancelled error, recording no outcome, as an interrupted check under `ktb run` does. `verify` checks the flag again before its commit, so one whose checks were cached or had all passed commits nothing either. A cancel for a verify still queued answers it as cancelled without running it. A cancelled verify no longer blocks a new one: it is taken and runs after. Only a commit already under way finishes and replies as usual: MCP lets a server ignore a cancel it cannot honour. With `detach = false` only the check's shell is killed, and the error says so. The flag is set only for the verify the worker is running and cleared, under the same mutex as the pending ids, when a verify starts and ends, so it never reaches another one. Stdin EOF still kills a running check through `hang_up` and exits 129; otherwise the server waits for the worker to finish queued requests before it exits. Cached records (dec-0cr82d, dec-8sgkq6) stay right across threads: a record the worker writes changes its kind's listing, which the reader's next call sees.

A running sync cannot be cancelled.

Islam's decision (2026-12-12): build the worker thread now. Not chosen: an async runtime, a thread per request, concurrent verifies, a second worker for sync (one more connection and model in memory, to save a verify the wait for a sync it would contend with).
