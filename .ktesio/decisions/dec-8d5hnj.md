+++
id = "dec-8d5hnj"
kind = "decision"
title = "Harden cache connections; vet a foreign cache file under an OS lock"
created = "2026-12-12"
links = ["implements:int-nw16mw", "implements:int-ax39nt", "depends_on:dec-wxpr8d"]
supersedes = ["dec-46j2em"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["storage"]
+++

Every cache connection sets SQLite's defensive flag, `trusted_schema=OFF` and `cell_size_check=ON` ahead of its first read, so a cache file's views, triggers and defaults call no function with side effects, and its schema and shadow tables take no direct writes. Trust in the file itself comes from `index.db.vetted`: the device and inode the file had when this machine made or vetted it (off unix its creation time, else its real path). A file that does not match, a clone's or a copy's, is checked once with `ls-files`, and only a clean empty answer counts as untracked: such a file is vetted as it is, so a copied checkout keeps its run state. A tracked one came with a clone: `Store::open` moves it to `index.db.from-git` with its `-wal` and `-shm`, starts a new cache and says on stderr how to untrack it. With no answer (no checkout here, the tool missing or refusing the repo) a file this machine did not make goes to `index.db.unvetted` the same way: a tarball can carry a cache too, and the cache is rebuildable, so run state is the price, paid once. A cache file that is a symlink goes there as well. A `.ktesio` or `.ktesio/cache` that is a symlink is refused with an error, never followed: the listing names no file beyond a link, so a committed `.ktesio/cache -> elsewhere/` would pass as untracked. Vetting, moving and creating run under the OS lock on `.ktesio/cache/vet.lock` (dec-wxpr8d: waits 10 s, the file is kept, and a dead holder's lock is let go by the OS, never judged stale by age), so two first opens never move each other's new cache, and stray sidecars are deleted only while no other ktb can be making the file; a sidecar that cannot be moved aside stops the open. Read-only readers (`status`, through `open_read_only`) write no state: they leave a cache the check does not call untracked unread, and vet an untracked one so the check runs once. Device and inode can change under a bind mount, an overlay copy-up or a restored CI cache: such a file is checked once more and kept when untracked. The tracked check and the lock are only for a file not yet vetted, never on the usual open. Not chosen: refusing to run until the cache is untracked, which stops every command over a file ktb can rebuild; calling `ls-files` on every open, which costs the cold-start budget.

This restates dec-46j2em with the OS lock in place of its create-new vet.lock; everything else stands.
