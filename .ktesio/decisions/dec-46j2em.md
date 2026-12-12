+++
id = "dec-46j2em"
kind = "decision"
title = "Harden cache connections; vet a cache file this machine did not make"
created = "2026-12-12"
links = ["implements:int-nw16mw"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["storage"]
+++

Every cache connection sets SQLite's defensive flag and `trusted_schema=OFF` ahead of its first read, so a cache file's views, triggers and defaults call no function with side effects, and its schema and shadow tables take no direct writes. Trust in the file itself comes from `index.db.vetted`: the device and inode (creation time off unix) the file had when this machine made or vetted it. A file that does not match, a clone's or a copy's, is checked once with `ls-files`: an untracked one is vetted as it is, so a copied checkout keeps its run state; a tracked one came with a clone, so `Store::open` moves it to `index.db.from-git` with its `-wal` and `-shm`, starts a new cache and says on stderr how to untrack it. Read-only readers (`status`, through `open_read_only`) write nothing, so they leave a tracked cache unread until a write moves it. A new cache first deletes a stray `-wal` and `-shm`, which SQLite would otherwise replay into it. The tracked check is made only for a file not yet vetted, never on the usual open. Not chosen: refusing to run until the cache is untracked, which stops every command over a file ktb can rebuild; calling `ls-files` on every open, which costs the cold-start budget.
