+++
id = "dec-70c90d"
kind = "decision"
title = "lock and re-check"
created = "2026-12-09"
links = ["depends_on:int-qn0s8w"]
supersedes = ["asm-pjrzfc"]
paths = ["crates/ktesio-model/src/lib.rs", "crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/status.rs"]
tags = ["docs", "guard", "import", "mcp", "migrate", "naming", "records", "release", "run", "schema", "status", "test", "verify"]
+++

moves.rs writes under .ktesio/cache/moves.lock and re-checks each intent

Concurrent move writers are serialized by a lock file under .ktesio/cache and a repeat move for an already-superseded record is skipped, rather than deterministic record ids (ids stay random per dec-4c7gnw)

Assumed: lock and re-check
