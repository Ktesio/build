+++
id = "int-nw16mw"
kind = "intent"
title = "A cache that came with a clone is not opened as trusted"
created = "2026-12-12"
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["storage"]
+++

The cache at `.ktesio/cache/index.db` is opened by every command and the MCP server. A repo can commit one (`add -f`, or no `.ktesio/.gitignore`), and a clone then opens a file someone else wrote: its copies of symbols and records answer `pack` and `recall`, its run state steers `status`, `plan` and `verify`, and its schema can hold views and triggers.
- ac1: every cache connection runs with SQLite's defensive flag on and `trusted_schema` off, set ahead of the first read.
- ac2: a tracked cache file is moved to `.ktesio/cache/index.db.from-git` with its `-wal` and `-shm`, a new cache starts, and a line on stderr says so and how to untrack it, the first time a command opens the cache to write; readers that write nothing (`status`) leave such a cache unread until then. An untracked cache, a copied one included, keeps its run state.
- ac3: open stays within the cold-start budget: the tracked check is made only for a cache file this machine has not vetted (`index.db.vetted` holds its device and inode), never on a vetted one.
