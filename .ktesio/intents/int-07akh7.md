+++
id = "int-07akh7"
kind = "intent"
title = "One command parses each record file once"
created = "2026-12-12"
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-mcp/src/lib.rs"]
+++

One command parsed every record file several times: `recall --text` twice, `check` twice, `digest` three times, MCP `plan` and `verify --commit` up to four, about 23 ms each on 420 records.

Out of scope: verify's own reload after it writes, which stays as it is.

ac1: a second `Repo::load` of a kind whose folder lists the same `.md` files with the same sizes and modified times returns what the first one parsed, without reading the files; clones of the `Repo` share it.
ac2: a file added, removed, or rewritten with another size or modified time is read again on the next `load`, so `create` in the same command and another process's writes are seen.
ac3: `Repo::forget` drops what was kept, and each MCP tool call starts from the files as they are.
ac4: on this repo, `recall --text`, `check` and `digest` use less CPU than before.
