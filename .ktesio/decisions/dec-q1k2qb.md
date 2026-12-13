+++
id = "dec-q1k2qb"
kind = "decision"
title = "A damaged cache file is reported with its remedy, never repaired"
created = "2026-12-13"
links = ["implements:int-gr9eha", "depends_on:dec-c01ssz"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-cli/src/doctor.rs"]
tags = ["storage"]
+++

Islam's decision (2026-12-12): when SQLite says the cache file `.ktesio/cache/index.db` is not a database or is malformed (codes NOTADB and CORRUPT only; busy, locked and I/O errors are not damage), every error from reading it names the file as damaged and gives the remedy in `ktesio_store::DAMAGED_REMEDY`, through one helper, `sql_error`, whichever table holds the bad page. `ktb doctor` calls `PRAGMA quick_check(1)`, so its row for the cache says `no` and doctor exits 3. The remedy is a person's step: stop the host's `ktb mcp`, then move the file with its `-wal` and `-shm` into a new `damaged-<time>` folder under the same names, so SQLite pairs them again and commits still in the log are kept; `mkdir` refuses an existing folder, so an earlier one is never overwritten. Never delete `.ktesio/cache/` or move the file alone: run state (dec-c01ssz) lives in it and cannot be derived. Nothing moves, repairs or salvages a damaged file automatically. This extends dec-dsqac3 (a file another version rewrote) and dec-46j2em (a file this machine did not make) to corruption, where ktb only reports. Not chosen: moving a damaged file aside on open, which loses run state silently on a transient misread; salvaging state tables, which is unbounded work for a rare event. Cost: quick_check reads every page, so only doctor uses it.
