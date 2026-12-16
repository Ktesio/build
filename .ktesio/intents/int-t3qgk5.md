+++
id = "int-t3qgk5"
kind = "intent"
title = "ktb keeps answering, and loses nothing, when a disk, cache or file fails"
created = "2026-12-16"
paths = ["crates/ktesio-store/src", "crates/ktesio-index/src/sync.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-cli/src"]
tags = ["storage", "index"]
+++

When the disk, the cache or a file can't be read or written, ktb says so and still answers what it can: no symbols of files that are gone, no "no open slices" from a cache it could not read, and no failed `recall` because the checkout is read-only. What people wrote under `.ktesio` is safe from half-written files and from links out of the repo. For full disks, read-only mounts, sparse and shared checkouts.

Out of scope: git refusing the checkout (int-t08761), a damaged cache file (dec-q1k2qb), and copying run state.

ac1: a file git lists that is gone from disk, can't be read or grew past `[index] max_file_kb` leaves the index on the next sync: `removed` counts it, `pack` no longer lists its symbols, and `check --all` calls a record on it `gone`.
ac2: files that fail to read all at once (a disk or mount that stops answering, a folder that can't be listed, none of the listed files there) keep their rows, and sync says so in `warning`.
ac3: the cache's write-ahead log is back to 4 MB or less after a large write, with another connection open.
ac4: `status` waits a moment for a busy cache, and when it can't read the run state it says why instead of reporting no open slice.
ac5: the cache's marker files are replaced whole, never written in place.
ac6: when the cache can't be written (a full disk, a read-only folder or file system, a failed write), `recall --text`, `pack`, `check` and `digest` answer from the index as last synced, with exit 0 and the reason in `stale`; commands that must write still fail.
ac7: with no cache and no way to make one, the same commands answer from an index built in memory and say so; nothing goes to a shared temp folder.
ac8: a full disk, a read-only cache and a failed disk read or write are named as such, with the free space and what to do, instead of SQLite's own words.
ac9: `record` and `share` refuse to write through a link under `.ktesio` that leaves the repo: exit 3, and nothing is written outside.
ac10: a confirmation, a shared routing file and a record are replaced whole, so a crash leaves the old file or the new one.
ac11: after `.ktesio/cache` is deleted, `share` still writes this clone's own file, not a second one.
ac12: `init` and `doctor` say so when git ignores `.ktesio`, since its records would never be committed.
ac13: in a sparse checkout that leaves `.ktesio` out, `status` says how to add it instead of shaping the product again.
ac14: after a rename that changes only upper and lower case, `check` reports the old path as gone on a file system that ignores case.
ac15: `init` keeps the line endings AGENTS.md has.
