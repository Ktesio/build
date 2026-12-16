+++
id = "dec-hv387f"
kind = "decision"
title = "check tells src/a.rs from src/A.rs on a file system that does not"
created = "2026-12-16"
links = ["implements:int-t3qgk5"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

`check` asked the disk whether a path the index lacks is there. macOS and Windows open `src/a.rs` when the file is `src/A.rs`, so after a case-only rename the record was never `gone`, and `stale`, which compares names byte for byte, no longer saw changes to the file: the record was cut loose without a word, and Linux answered differently.

Such a path is now also looked up in the listing of each folder on its way. It is gone when a folder holds the name in another case and not as written. Each folder is read once per `check`. A folder that can't be listed, and a name stored in another Unicode form than git gives, count as there: only case tells two files apart here.

Not chosen: git's list of files, since records may name untracked ones; testing first whether the file system ignores case, which is one more rule to keep for a read that costs about 25 ms on 50,000 files.
