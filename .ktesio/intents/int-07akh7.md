+++
id = "int-07akh7"
kind = "intent"
title = "One command parses each record file once"
created = "2026-12-12"
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-mcp/src/lib.rs"]
+++

One command parsed every record file several times: `recall --text` twice, `check` twice, `digest` three times, MCP `plan` and `verify --commit` up to four, about 23 ms each on 420 records.

Out of scope: verify's own reload after it writes, which stays as it is.

ac1: a second `Repo::load` of a kind whose folder lists the same `.md` files with the same sizes, modified times and, on unix, inodes and change times returns what the first one parsed, without reading the files; clones of the `Repo` share it.
ac2: a file added, removed or rewritten is read again on the next `load` (on unix also a same-size edit that keeps the modified time), so a write in the same command and another process's writes are seen; a new file makes only its own kind parse again.
ac3: `Repo::forget` drops what was kept, and each MCP tool call starts from the files as they are.
ac4: on this repo, `recall --text`, `check` and `digest` use less CPU than before.
ac5: a listing that cannot vouch for a file is parsed again on every load: a symlink, or a file whose time is in whole seconds and less than 2 s old; a symlink to nothing is reported as `a link to nothing`.
