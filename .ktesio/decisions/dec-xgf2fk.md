+++
id = "dec-xgf2fk"
kind = "decision"
title = "Read repo files only as regular files inside the root, with a byte bound"
created = "2026-12-12"
links = ["implements:int-1f33gv"]
paths = ["crates/ktesio-model/src/util.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-guard/src/route.rs"]
tags = ["index"]
+++

`ktesio_model::repo_file` decides whether a path may be read: a regular file, or a symlink whose resolved path lies inside the canonical repo root and is a regular file. Everything else is an `InvalidInput` error: a link out of the repo, a device, a FIFO, a folder. `read_repo_file` adds a byte bound and reads at most one byte past it (`Read::take`), since a stat size can lie. Only symlinks are resolved, so a plain file costs one `lstat` more than before; folders on the way are not resolved per file, because `ls-files` lists no file under a linked folder and the index walk skips links.

Index sync drops a refused path from the index, so what an older build read through such a link stops being served. Record loading lists a refused file, and a kind folder that resolves outside the repo, in `invalid` (256 KiB bound per record file) rather than failing every command. Plan's sizing reads a file for its `match` text up to 32 MiB and counts lines only of a file that passes.

Not chosen: refusing every symlink, since repos link files inside themselves on purpose; resolving each path's folders, which costs a `realpath` per file for a case the file listing does not produce. Other readers of repo files (import, check, verify) keep their reads; they are follow-ups.
