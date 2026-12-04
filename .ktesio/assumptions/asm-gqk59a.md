+++
id = "asm-gqk59a"
kind = "assumption"
title = "cache marker"
created = "2026-12-04"
links = ["depends_on:int-qn0s8w"]
paths = ["crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/src/restate.rs", "crates/ktesio-cli/tests/status_moves_sync.rs", "crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/lib.rs", "crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/record.rs"]
tags = ["docs", "guard", "import", "mcp", "migrate", "naming", "records", "release", "run", "schema", "status", "test", "verify"]
confidence = 0.85
leash = 2
+++

sync keeps its window in a .ktesio/cache/moved marker (last commit it moved for), so a second sync writes nothing

Assumed: cache marker
