+++
id = "dec-q1k2qb"
kind = "decision"
title = "A damaged index.db is reported with its remedy, never repaired"
created = "2026-12-13"
links = ["implements:int-gr9eha", "depends_on:dec-c01ssz"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-cli/src/doctor.rs"]
tags = ["storage"]
+++

Islam's decision (2026-12-12): when SQLite says `.ktesio/cache/index.db` is not a database or is malformed (codes NOTADB and CORRUPT only; busy, locked and I/O errors are not damage), open, migrate and sync fail with one error that names the file and the remedy, and `ktb doctor` runs `PRAGMA quick_check(1)` so its `index` row says `no` and doctor exits 3. The remedy moves the file aside, `mv .ktesio/cache/index.db .ktesio/cache/index.db.corrupt && ktb sync`, never deletes `.ktesio/cache/`: run state (dec-c01ssz) lives in the same file and cannot be rebuilt, so the moved file keeps it for a person to salvage. Nothing moves, repairs or salvages the file automatically: a person decides. This extends dec-dsqac3 (rebuild an index another version rewrote) and dec-46j2em (move aside a cache this machine did not make) to a damaged file, where ktb only reports. Not chosen: moving a damaged file aside on open, which loses run state silently on a transient misread; salvaging state tables from it, which is unbounded work for a rare event. Cost: quick_check reads every page, so only doctor runs it.
