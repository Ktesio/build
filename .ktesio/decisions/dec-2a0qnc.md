+++
id = "dec-2a0qnc"
kind = "decision"
title = "Zero-copy KTE2 vocabulary, mmap vector slab, and O(1) recall_ids fast path"
created = "2026-12-25"
links = ["implements:int-fx8wvh", "depends_on:dec-87434f"]
paths = ["crates/ktesio-embed/src/lib.rs", "crates/ktesio-embed/src/convert.rs", "crates/ktesio-store/src/slab.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-model/src/rec_cache.rs", "crates/ktesio-model/src/record.rs", "scripts/syscalls.py"]
tags = ["perf", "storage", "index"]
subject = "engine-speed-kte2-slab-o1"
+++

To make ktb's hot paths an order of magnitude faster at scale while staying strictly under 28 MB (+10 KB binary delta):

- `KTE2` model format (`crates/ktesio-embed`): stores a sorted 12-byte-per-entry vocabulary index table and UTF-8 string pool directly in the memory-mapped `model.kte`, eliminating the ~30k `Box<str>` `HashMap` allocations on `Model::load` (binary search over mmap). Legacy `KTE1` files remain readable transparently. `Vector::dot` uses a safe 16-byte chunked 4-lane accumulator that auto-vectorizes to NEON/AVX2.
- Contiguous mmap'd vector slab (`crates/ktesio-store/src/slab.rs`, `.ktesio/cache/vectors.slab`): written atomically beside `index.db` keyed by `generation` with `xxh3_64` footer; `ktesio-context` scores vectors directly from mmap (binary search when selective, sequential scan when sweeping), falling back transparently to SQLite `emb` for in-memory, missing, stale, or corrupt slabs.
- O(1) `recall <id>` and lightweight `status` (`crates/ktesio-model/src/rec_cache.rs`, `record.rs`, `ops.rs`): `rec_cache` v2 switches checksums from byte-by-byte FNV-1a to `xxh3_64`, keeps payload slices zero-copy inside the file buffer, and records each kind directory's `DirStamp`. `recall_ids` checks the directory stamp + `lstat`s only the requested `<id>.md` file(s) and inspects only relevant kinds (0 stat calls per record in `scripts/syscalls.py`). `ops::status` uses `Repo::load_for_status`, decoding only `Kind::Intent` bodies while reading active assumption/question counts and supersedes edges directly from warm kind caches without deserializing decision bodies.
