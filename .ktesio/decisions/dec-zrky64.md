+++
id = "dec-zrky64"
kind = "decision"
title = "Module edges come from exported-name matching at file level"
created = "2026-11-26"
paths = ["crates/ktesio-index/src/sync.rs"]
subject = "module-edges"
+++

Each file stores the sorted hashes of its identifiers (3+ chars). An edge A -> B with weight w means A mentions w distinct top-level exported names defined in B. Names defined in more than 8 files, and a short list of generic names (new, get, parse, ...), are ignored. It is language-agnostic, needs no import resolution, and is recomputed in one pass when any file changes (tens of ms at 100k lines). Precise import graphs per language can replace it later without changing the store.
