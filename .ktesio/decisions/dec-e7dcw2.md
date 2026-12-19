+++
id = "dec-e7dcw2"
kind = "decision"
title = "Cache key hashes every path the raw diff names"
created = "2026-12-19"
links = ["depends_on:int-7j94kj"]
supersedes = ["asm-0m358b"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["guard", "perf", "run", "status", "storage", "test", "unattended", "verify"]
+++

At 49bf4b7e, tree_key_runs_no_external_diff changed a raw-diff path absent from files, observed a new key and confirmed staging preserved it.

Hash the content of every path the raw diff names, not only the given files, since a working-tree side reads as zeros
