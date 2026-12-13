+++
id = "dec-kqxya8"
kind = "decision"
title = "Revision and staged citation scans reuse the per-blob grep cache"
created = "2026-12-12"
links = ["implements:int-ax39nt"]
paths = ["crates/ktesio-model/src/scan.rs", "crates/ktesio-model/src/progress.rs"]
tags = ["status"]
+++

The citation scans of a revision (the windows `ktb sync` reads for status moves, the before side of `ktb verify`) and of the staged files (its after side) read `.ktesio/cache/scan`. `git ls-tree -r` lists a revision's blobs; the staged side takes the blob ids from the git index file. Git decides per path, from the `diff` and `binary` attributes, whether a file is binary, so a cached blob is served only at the path where the git index holds it now, and a grepped blob is stored only when grepped at that path. Blobs the cache lacks, moved or renamed files and skip-worktree or assume-valid entries go to `git grep` as literal pathspecs; past 256 misses one full grep runs. Old revisions never grow the cache. Symlinks, submodules, conflicted and intent-to-add entries are left out without a grep, as git leaves them out. These scans grep every pattern the work-tree scan greps, so one cache serves all three; the extra patterns only add lines without a citation. The lines equal a full `git grep` of the revision or `--cached`, the built-in excluded folders filtered out of the listing.

A blob's lines as the work tree showed them stand for its lines in git only when nothing rewrites a file on checkout. When an attributes file (tracked, the top folder's, `info/attributes`, the user or system file) names `filter`, `working-tree-encoding` or `ident`, can't be read, or `core.attributesFile` is set in any config (a linked worktree's own `config.worktree` included) or config comes from the environment, these scans skip the cache and grep in full. Not looked for: an untracked `.gitattributes` below the top folder, and files a config `[include]` names. Still possible: a blob the index held at a path git reads as binary, then holds at one it reads as text (or the reverse), keeps the first path's lines until the blob changes. The scans stay under the moves lock, so dec-tc2cgn is unchanged.

Why: sync ran a full-tree grep per revision under the moves lock, and verify two per task, at about 6 ms per MB; with a warm cache each becomes one ls-tree plus the changed blobs.

Not chosen: a separate cache of matches read from blobs (exact by construction, but the first revision scan after a pull would grep the whole tree again); moving the base and head scans before the lock (would refine dec-tc2cgn).
