+++
id = "asm-pjrzfc"
kind = "assumption"
title = "lock and re-check"
created = "2026-12-04"
links = ["depends_on:int-qn0s8w"]
paths = ["crates/ktesio-model/src/lib.rs", "crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/status.rs"]
tags = ["docs", "guard", "import", "mcp", "migrate", "naming", "records", "release", "run", "schema", "status", "test", "verify"]
confidence = 0.8
leash = 2
+++

Concurrent move writers are serialized by a lock file under .ktesio/cache and a repeat move for an already-superseded record is skipped, rather than deterministic record ids (ids stay random per dec-4c7gnw)

Assumed: lock and re-check
