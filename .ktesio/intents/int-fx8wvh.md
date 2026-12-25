+++
id = "int-fx8wvh"
kind = "intent"
title = "Zero-copy KTE2 embeddings, SIMD vector slab, and O(1) recall and status"
created = "2026-12-23"
paths = ["crates/ktesio-embed/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-model/src/progress.rs"]
+++

Make ktb's hot read and search paths 10x faster at scale without raising the 28 MB binary ceiling. For developers running ktb in repos with thousands of records and tens of thousands of source files.

Out of scope: replacing git subprocesses (separate intent), parallel ktb run or verify (separate intent), changing the default embedding model weights.

ac1: model.kte supports a zero-copy KTE2 format with a memory-mapped sorted vocabulary table (zero heap HashMap allocations on Model::load) and reads legacy KTE1 files transparently.
ac2: quantized int8 embeddings are stored in a contiguous memory-mapped vector slab synced with index.db and scored with SIMD-friendly dot products, giving identical top-k recall/pack results faster than SQLite blob scans.
ac3: `ktb recall <id>` resolves a single record in O(1) without scanning every record file on disk, and `ktb status` reuses cached summary counters in SQLite when records and HEAD are unchanged.
ac4: all existing cold-start, pack, scale, recall quality, syscall, and binary size (< 28 MB) budgets remain green.
