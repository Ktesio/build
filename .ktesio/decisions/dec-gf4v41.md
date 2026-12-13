+++
id = "dec-gf4v41"
kind = "decision"
title = "Implicit syncs fetch the model briefly; init and ktb sync fully"
created = "2026-12-13"
links = ["implements:int-gr9eha", "depends_on:dec-5t0f34", "depends_on:dec-8n0gyv", "depends_on:dec-5x17c8"]
paths = ["crates/ktesio-index/src/sync.rs", "crates/ktesio-embed/src/convert.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["embeddings"]
+++

Decided by Islam (2026-12-12): a sync another command runs first gets a short limit on fetching the embedding model (no retry, 3 s to connect); `ktb init` and an explicit sync fetch it with the full limits; a failed fetch in init is a note, not an init failure.

- Implicit sync (the one `pack`, `recall --text`, `plan`, `verify`, `check` and `import` run first): curl `--retry 0 --connect-timeout 3 --max-time 30` a file, no wait for another ktb's fetch lock, and at most one try an hour (`embed_try`). A black-holed network now costs about 3 s, not about 33 s inside a single-threaded MCP call. This supersedes dec-5t0f34's fetch limits for these syncs only; the rest of dec-5t0f34 stands, so it is not marked superseded.
- `ktb sync`, MCP `sync` and `ktb init`: dec-5t0f34's limits (three tries, 10 s to connect, 600 s a try, up to 31 minutes for the lock). They try whenever the model file is missing, without the hourly gate: someone asked for them, and the implicit sync's reply names `ktb sync` as the remedy. This narrows dec-8n0gyv's once-an-hour retry to implicit syncs. A failed try still starts the hour for implicit syncs.
- `ktb init` fetches after it writes its files, not on a dry run, and only when a hub model's file is missing; a local model folder is never fetched. Its reply carries `embeddings`: `on (<model>)`, or `off (model not fetched: <why>; run ktb sync)`, and it exits 0.
- A hub model that is missing and was not fetched reports `model not fetched: run ktb sync`. Doctor stays offline.

Not chosen: dropping the implicit fetch, since repos set up before this release, or a cleared cache, would stay without a model until someone ran `ktb sync`. 30 s a file brings the default model's 30 MB down over about 1 MB/s; a slower link gets it from init or `ktb sync`.
