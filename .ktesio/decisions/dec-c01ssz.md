+++
id = "dec-c01ssz"
kind = "decision"
title = "Run state lives in SQLite state tables that are never dropped"
created = "2026-11-26"
paths = ["crates/ktesio-store"]
tags = ["storage"]
subject = "state-storage"
+++

slices, tasks, outcomes, asm_uses, verify_cache and triage are state: CREATE IF NOT EXISTS plus additive ALTERs only. Index tables (files, syms, edges, recs, emb, packs, FTS) are dropped and rebuilt when SCHEMA changes. Why: the index is derivable from git; outcomes and leash use are not, and they are what the router learns from.
