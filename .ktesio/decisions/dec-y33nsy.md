+++
id = "dec-y33nsy"
kind = "decision"
title = "SQLite quantized vectors with amortized GC from 50,000 files up and per-item lookups"
created = "2026-12-17"
links = ["implements:int-gc2p19"]
supersedes = ["dec-0ncvrj"]
paths = ["crates/ktesio-store", "crates/ktesio-index/src/sync.rs"]
tags = ["storage", "perf"]
subject = "vector-store"
+++

Vectors live in SQLite as quantized i8 blobs (4-byte scale + dim bytes); no LanceDB, no Arrow, and no async runtime. Only exported symbols, module summaries and records get vectors, keyed by the hash of the embedded text (salted with the model id), so re-parsing a file whose symbols did not change re-embeds nothing. Brute-force dot product stays until a repo passes ~500k embedded items.

Unreferenced vectors are swept on every sync below 50,000 files. From 50,000 files up, vector cleanup is amortized: sync tracks deleted/replaced row churn in `meta.emb_churn` and runs the full `NOT IN` sweep once churn reaches 10% of `emb`, on `--full`, or on a model change. When `todo` is under 5% of `emb`, `embed_pending` checks `SELECT 1 FROM emb WHERE h=?1` per item instead of loading every hash.

This restates dec-0ncvrj while narrowing its per-sync vector cleanup clause at 50,000+ files.
