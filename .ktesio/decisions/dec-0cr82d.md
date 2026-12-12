+++
id = "dec-0cr82d"
kind = "decision"
title = "Repo::load keeps parsed records while a kind's folder lists the same files"
created = "2026-12-12"
links = ["implements:int-07akh7"]
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["perf"]
+++

`Repo::load` keeps what it parsed, per kind, in the `Repo` (shared by its clones), and reuses it while that kind's folder lists the same `.md` files with the same sizes and modified times and, on unix, the same inodes and change times (with nanoseconds), read without following links. Each load lists the folders and reads the file times, which costs a fraction of parsing. A kind is parsed again on every load while its listing cannot vouch for a file: a symlink (its target can change without the link), or a file whose modified or change time is in whole seconds and less than 2 s old (a racy-timestamp rule, for file systems with one-second times). A write through the `Repo` drops nothing: a new file changes only its own kind's listing. A symlink to nothing, which made `load` fail before, is reported as `a link to nothing` in `bad`; a file gone between listing and reading is left to the next load. Left open: off unix a listing is names, sizes and modified times only, so a same-size edit that keeps the modified time to the nanosecond goes unseen until `forget`. The MCP session keeps one `Repo` for its life, so each tool call drops it first: a file may be edited between calls. Callers keep their own loads, so sync, `recall`, `check` and `digest` share one parse because they share the `Repo`. A write through any path, another process's move under the moves lock included, is seen because the listing changes.

Why: one command parsed all records two to four times, about 23 ms each on 420 records.

Not chosen: dropping it only on known writes, which would hide what another process wrote, and the moves lock depends on reading that again; passing the loaded records down every call chain, which changes a dozen signatures; hashing file contents, which reads every file anyway.
