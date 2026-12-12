+++
id = "dec-kqxya8"
kind = "decision"
title = "Revision and staged citation scans reuse the per-blob grep cache"
created = "2026-12-12"
links = ["implements:int-ax39nt"]
paths = ["crates/ktesio-model/src/scan.rs", "crates/ktesio-model/src/progress.rs"]
tags = ["status"]
+++

The citation scans of a revision (the windows `ktb sync` reads for status moves, the before side of `ktb verify`) and of the staged files (its after side) read `.ktesio/cache/scan`. `git ls-tree -r` lists a revision's blobs; the staged side takes the blob ids from the git index file. A blob the cache holds is served from it, and only the missing ones go to `git grep` as literal pathspecs; past 256 misses one full grep runs. Blobs grepped this way are stored only when the git index holds them now, so old revisions never grow the cache. These scans grep every pattern the work-tree scan greps, so one cache serves all three; the extra patterns only add lines without a citation. The lines equal a full `git grep` of the revision or `--cached`, the built-in excluded folders filtered out of the listing.

A blob's lines as the work tree showed them stand for its lines in git only when nothing rewrites a file on checkout. When an attributes file (tracked, the top folder's, `info/attributes`, the user or system file) names `filter`, `working-tree-encoding` or `ident`, can't be read, or `core.attributesFile` or config from the environment is set, these scans skip the cache and grep in full. Not looked for: an untracked `.gitattributes` below the top folder, and files a config `[include]` names. As the work-tree cache already does, a blob's lines count as the same at every path, which only attributes marking one path binary and not another could break. The scans stay under the moves lock, so dec-tc2cgn is unchanged.

Why: sync ran a full-tree grep per revision under the moves lock, and verify two per task, at about 6 ms per MB; with a warm cache each becomes one ls-tree plus the changed blobs.

Not chosen: a separate cache of matches read from blobs (exact by construction, but the first revision scan after a pull would grep the whole tree again); moving the base and head scans before the lock (would refine dec-tc2cgn).
