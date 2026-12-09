+++
id = "dec-4tkb68"
kind = "decision"
title = "cache marker"
created = "2026-12-09"
links = ["depends_on:int-qn0s8w"]
supersedes = ["asm-gqk59a"]
paths = ["crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/src/restate.rs", "crates/ktesio-cli/tests/status_moves_sync.rs", "crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/lib.rs", "crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/record.rs"]
tags = ["docs", "guard", "import", "mcp", "migrate", "naming", "records", "release", "run", "schema", "status", "test", "verify"]
+++

moves.rs keeps the last moved HEAD in .ktesio/cache/moved

sync keeps its window in a .ktesio/cache/moved marker (last commit it moved for), so a second sync writes nothing

Assumed: cache marker
