+++
id = "dec-0ncvrj"
kind = "decision"
title = "Vectors live in SQLite as quantized blobs; no LanceDB"
created = "2026-11-26"
paths = ["crates/ktesio-store"]
subject = "vector-store"
+++

The plan named LanceDB. Only exported symbols, module summaries and records get vectors, a few thousand to tens of thousands per repo, so a brute-force integer dot product over i8 vectors (4-byte scale + dim bytes) takes milliseconds and needs no second database, no Arrow and no async runtime. Vectors are keyed by the hash of the text they embed (salted with the model id), so re-parsing a file whose symbols did not change re-embeds nothing, and unreferenced vectors are dropped at the end of each sync. Revisit only if a repo passes ~500k embedded items.
