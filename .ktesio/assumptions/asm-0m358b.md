+++
id = "asm-0m358b"
kind = "assumption"
title = "Hash the content of every path the raw diff names, not only the given files, since a working-tree side read..."
created = "2026-12-13"
links = ["depends_on:int-7j94kj"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["guard", "perf", "run", "status", "storage", "test", "unattended", "verify"]
confidence = 0.9
leash = 50
+++

Hash the content of every path the raw diff names, not only the given files, since a working-tree side reads as zeros
