+++
id = "int-jcpzfq"
kind = "intent"
title = "A cache error after verify's commit keeps the reply, and a cache another ktb version rebuilt is rebuilt again"
created = "2026-12-02"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-index/src/sync.rs"]
tags = ["verify", "storage"]
+++

Issue #187: `ktb verify --commit --json` passed a task and committed it, then printed only `index: table rec_fts has no column named head` and no reply. It had opened the cache at schema 5; during its check an older `ktb` (schema 4) opened the same cache and rebuilt the index for its own schema. The sync after the commit then wrote to tables of the other shape, and that error replaced the reply.
ac1: once `verify --commit` has committed, a failure updating the cache after the commit (index sync or run-state write) does not replace the reply: it still says `pass`, the `sha` and `index_error`, and exits 0, over the CLI and over MCP.
ac2: a `ktb` that has the cache open and finds its index rebuilt by another version for another schema, older or newer, rebuilds it for its own at the next sync instead of failing on a missing column; run state is kept.
ac3: opening a cache whose stored schema is older or newer than this build's rebuilds the index and keeps run state.
