+++
id = "dec-st8qtg"
kind = "decision"
title = "Persist parsed records per entry in binary .ktesio/cache/records-<kind> files"
created = "2026-12-17"
links = ["implements:int-5npzcx", "depends_on:dec-8sgkq6"]
paths = ["crates/ktesio-model/src/rec_cache.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-model/src/ops.rs", "crates/ktesio-model/src/util.rs"]
tags = ["perf"]
+++

Each record kind persists its parsed valid records in `.ktesio/cache/records-<kind>`, a hand-rolled binary file with a magic header, format version, `ktb` version, `.ktesio/installed` stamp bytes, write timestamp, per-entry stat directory (name, size, mtime, and Unix inode and ctime), a compact supersedes table, record payloads, and an FNV-1a checksum.

Every entry is checked against the kind folder's current stat listing: unchanged non-symlink entries that are not racy (whole-second mtime/ctime within 2 s of now or at/after the cache write second, or sub-second time at/after the cache write instant) are reused; edited, new, symlinked or racy entries are parsed from disk, reusing the listing's metadata to drop the duplicate lstat. `recall <id>` reads only the supersedes table and requested payloads on a warm cache.

Cache files over 64 MiB, corrupt, truncated, mismatched in version or stamp, or reached through a symlink under `.ktesio/cache/` are ignored and rebuilt atomically; write failures (read-only checkout, full disk) are ignored so reads never fail.

Why: CLI commands previously opened and parsed every record on every call (~29 us/record on macOS). Storing per-entry binary caches outside SQLite keeps `status` and `recall <id>` incremental across CLI invocations without a schema bump or coupling to index sync.

Not chosen: serving records from `index.db` (goes stale on every record write until `sync` and couples record loading to index schema); adding a serialization crate (unnecessary dependency and binary size).
