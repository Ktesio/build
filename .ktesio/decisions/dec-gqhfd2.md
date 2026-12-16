+++
id = "dec-gqhfd2"
kind = "decision"
title = "Sync drops a file it can't read, and keeps its rows when the disk fails"
created = "2026-12-16"
links = ["implements:int-t3qgk5", "implements:int-1f33gv", "depends_on:dec-zy29gd"]
supersedes = ["dec-xgf2fk"]
paths = ["crates/ktesio-model/src/util.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-guard/src/route.rs"]
tags = ["index"]
+++

`ktesio_model::repo_file` decides whether a path may be read: a regular file, or a symlink whose resolved path lies inside the canonical repo root and is a regular file. Everything else is an `InvalidInput` error: a link out of the repo, a device, a FIFO, a folder. `read_repo_file` adds a byte bound and reads at most one byte past it (`Read::take`), since a stat size can lie. It opens without blocking or taking a terminal (`O_NONBLOCK | O_NOCTTY` on unix) and reads only when the handle is a regular file with the device and inode it checked, so a swap between check and open is refused. Only symlinks are resolved, not the folders on the way: `ls-files` lists no file under a linked folder and the index walk skips links.

Index sync drops the row of a listed file it can't use: a refused path, a link that no longer resolves, a file that is gone (deleted without `git rm`), one this user may not read, one over `max_file_kb`. Before, the last three kept their old symbols: `pack` sent agents to files that were not there and `check` called a record on one `stale`, not `gone`. An unchanged file is not opened, so one that only lost its read permission leaves with its next change.

A disk that fails must not empty the index. A read that fails otherwise (an I/O error, a stale mount, too many open files) says nothing of the file, so its row stays. So do all rows when not one of several listed files is there, and those under a folder the walk outside git can't list. Each is named in `warning`, records still sync, and `ktb sync --full` drops what is really gone. When git itself refuses, nothing is written (dec-zy29gd).

Record loading lists a refused file, and a kind folder that resolves outside the repo, in `invalid` (256 KiB bound per record file) rather than failing every command, as it does any other error reading one file; only an unreadable kind folder stops the load. A `.ktesio` linked outside the repo loads no records. Plan's sizing reads a file for its `match` text up to 32 MiB and counts lines only of a file that passes; a path a task names must also sit in a folder that resolves inside the repo.

Not chosen: refusing every symlink, since repos link files inside themselves on purpose; resolving each path's folders, a `realpath` per file for a case the listing does not produce; dropping rows on any error, which re-parses and embeds a whole tree after one bad mount. Import, check and verify keep their own reads.
