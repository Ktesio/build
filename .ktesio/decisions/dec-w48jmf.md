+++
id = "dec-w48jmf"
kind = "decision"
title = "A sync with nothing to do takes no lock and loads nothing"
created = "2026-12-13"
links = ["implements:int-gr9eha", "depends_on:dec-0rka11", "depends_on:dec-0cr82d"]
paths = ["crates/ktesio-index/src/sync.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["index", "perf"]
+++

Restores what dec-0rka11 meant by "a stat pass when nothing changed"; its ~10 ms figure had gone stale, as a no-op sync read every record (53 ms) and spawned `git rev-parse HEAD` (11 ms) inside the write lock. Supersedes nothing: dec-dsqac3's schema re-check stays on the write path.

Before the write lock, sync now starts `git rev-parse HEAD` beside `ls-files`, and hashes the record folders' listing (each `.md` entry's name, size, mtime and, on unix, inode and ctime in ns, as dec-0cr82d's `Repo::load` checks them). `rec_print` in meta holds that hash and the generation the copy is good for. A match skips reading records; otherwise (or with `--full`) they are read and their row hashes checked against the copy before the lock. Any other write to the index bumps or drops the generation, an older ktb's included, so the print stops matching; a sync that only changed files carries it over its own bump. A listing with a symlink or a racy time is never stored. The model loads only when something will be embedded (a changed file or record, or a row with no vector), or when its file identity differs from `embed_file` (dec-wk8x64).

With no file, record, HEAD or model file changed and no row waiting for a vector, sync returns with no transaction, no model load and no write. It still counts symbols and edges for the reply. HEAD (meta and `.ktesio/cache/synced`) is written only when it moved. `put_pack` is best-effort. `recall --text` and `pack` reuse the model the sync loaded; the MCP server keeps it between requests, keyed by spec and file identity.

One bench-pack run with BENCH_PACK_RUNS=9, 100k lines and 400 records: a no-op sync took 34 ms CPU (28 ms wall), against 45-51 ms CPU (55 ms wall) in two runs before; 8 parallel `recall --text` took 124 ms wall, against 56 ms for one alone and 338-737 ms before. Off unix the listing is names, sizes and mtimes, as dec-0cr82d leaves open.

Not chosen: skipping the two count queries, which would report 0 symbols.
