+++
id = "dec-1jaaz6"
kind = "decision"
title = "Harden cache connections; vet a foreign cache file, and wait for a git that gives no answer"
created = "2026-12-16"
links = ["implements:int-nw16mw", "implements:int-ax39nt", "implements:int-t08761", "depends_on:dec-wxpr8d"]
supersedes = ["dec-8d5hnj"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["storage"]
+++

Every cache connection sets SQLite's defensive flag, `trusted_schema=OFF` and `cell_size_check=ON` ahead of its first read, so a cache file's views, triggers and defaults call no function with side effects, and its schema and shadow tables take no direct writes. Trust in the file itself comes from `index.db.vetted`: the device and inode the file had when this machine made or vetted it (off unix its creation time, else its real path). A file that does not match, a clone's or a copy's, is checked once with `ls-files`, and only a clean empty answer counts as untracked: such a file is vetted as it is, so a copied checkout keeps its run state. A tracked one came with a clone: `Store::open` moves it to `index.db.from-git` with its `-wal` and `-shm`, starts a new cache and says on stderr how to untrack it. With no checkout here to ask, a file this machine did not make goes to `index.db.unvetted` the same way: a tarball can carry a cache too. The line on stderr says the moved file holds run state and how to take it back. A cache file that is a symlink goes there as well.

In a checkout whose git gives no answer (over its time limit, missing, refusing the folder, or pointed at another repo by an inherited `GIT_INDEX_FILE` or the like, dec-n577fx) the open fails with git's error, and the file is neither read nor moved. Plans, tasks and spend are in it and can't be rebuilt.

A `.ktesio` or `.ktesio/cache` that is a symlink is refused with an error, never followed: the listing names no file beyond a link, so a committed `.ktesio/cache -> elsewhere/` would pass as untracked. Vetting, moving and creating run under the OS lock on `.ktesio/cache/vet.lock` (dec-wxpr8d: waits 10 s, the file is kept, and a dead holder's lock is let go by the OS, never judged stale by age), so two first opens never move each other's new cache, and stray sidecars are deleted only while no other ktb can be making the file; a sidecar that cannot be moved aside stops the open. Read-only readers (`status`, through `open_read_only`) write no state: they leave a cache the check does not call untracked unread, and vet an untracked one so the check runs once. Device and inode can change under a bind mount, an overlay copy-up or a restored CI cache: such a file is checked once more and kept when untracked. The tracked check and the lock are only for a file not yet vetted, never on the usual open.

Not chosen: refusing to run until the cache is untracked, which stops every command over a file ktb can rebuild; calling `ls-files` on every open, which costs the cold-start budget; moving the file aside on any failure, as dec-8d5hnj had it, where one slow `core.fsmonitor` hook lost the plan.

This restates dec-8d5hnj with that one change; everything else stands.
