+++
id = "dec-adwehj"
kind = "decision"
title = "Status says when it can't read run state, and reads a read-only cache folder"
created = "2026-12-16"
links = ["implements:int-t3qgk5", "depends_on:dec-1jaaz6"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-guard/src/lib.rs", "crates/ktesio-model/src/ops.rs"]
tags = ["storage"]
+++

`status` used to turn every error from the cache into "no open slices", so `next` told people to shape the product again while a slice was waiting. `local_at` now returns the reason, the reply carries it in `run_state`, and `next.why` says an open slice may be missing. A cache that was never made, or whose tables another ktb is still making, is no error. Status still answers, with exit 0: the rest of it comes from files and git.

`open_read_only` makes its first read itself, so a cache that can't be read is known there. A clean close deletes the `-wal` and `-shm`, and SQLite can't open a WAL database without them in a read-only folder or on a full disk; with nothing left in a `-wal` the file is opened as `immutable` instead, which needs no file beside it. With commits left in a `-wal` it stays an error: the newest run state would be missing in silence.

The write-ahead log is cut back to 4 MB (`journal_size_limit`), the size SQLite checkpoints at anyway; before, a `ktb mcp` that stayed open kept it at the size of the largest write, which a full sync makes as large as the index. The marker files go through `write_atomic`.

Not chosen: a 250 ms busy timeout on the read-only open. rusqlite already waits 5 s, so it would only give up sooner. A statement cache of 64 instead of 16: measured on this repo's index, `pack` took 60 ms CPU against 62, and 60 MCP calls in one session 52 ms each against 53, which is noise.
