+++
id = "dec-0cr82d"
kind = "decision"
title = "Repo::load keeps parsed records while a kind's folder lists the same files"
created = "2026-12-12"
links = ["implements:int-07akh7"]
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["perf"]
+++

`Repo::load` keeps what it parsed, per kind, in the `Repo` (shared by its clones), and reuses it while that kind's folder lists the same `.md` files with the same sizes and modified times. Each load lists the folders and reads the file times, which costs a fraction of parsing. `Repo::create` drops what was kept after it writes, since a file system with coarse times can keep a folder's listing the same. The MCP session keeps one `Repo` for its life, so each tool call drops it first: a person may edit a file between calls. Callers keep their own loads, so sync, `recall`, `check` and `digest` share one parse because they share the `Repo`. A write through any path, another process's move under the moves lock included, is seen because the listing changes.

Why: one command parsed all records two to four times, about 23 ms each on 420 records.

Not chosen: dropping it only on known writes, which would hide what another process wrote, and the moves lock depends on reading that again; passing the loaded records down every call chain, which changes a dozen signatures; hashing file contents, which reads every file anyway.
