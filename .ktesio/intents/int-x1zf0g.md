+++
id = "int-x1zf0g"
kind = "intent"
title = "A cache error after verify's commit keeps the reply, and an index an older ktb rebuilt is rebuilt again"
created = "2026-12-16"
supersedes = ["int-jcpzfq"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-index/src/sync.rs"]
tags = ["verify", "storage"]
+++

Issue #187: `ktb verify --commit --json` passed a task and committed it, then printed only `index: table rec_fts has no column named head` and no reply. It had opened the cache at schema 5; during its check an older `ktb` (schema 4) opened the same cache and rebuilt the index for its own schema. The sync after the commit then wrote to tables of the other shape, and that error replaced the reply.

Only an older schema is rebuilt. An index of a newer schema is kept and named, as int-755psf#ac7 has it.

ac1: once `verify --commit` has committed, a failure updating the cache after the commit (index sync or run-state write) does not replace the reply: it still says `pass`, the `sha` and `index_error`, and exits 0, over the CLI and over MCP.
ac2: a `ktb` that has the cache open and finds its index rebuilt by an older version for an older schema rebuilds it for its own at the next sync instead of failing on a missing column; run state is kept.
ac3: opening a cache whose stored schema is older than this build's rebuilds the index and keeps run state.
