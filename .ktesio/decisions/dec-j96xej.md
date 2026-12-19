+++
id = "dec-j96xej"
kind = "decision"
title = "Module edges use exported-name matching, incremental from 50,000 files up"
created = "2026-12-17"
links = ["implements:int-gc2p19"]
supersedes = ["dec-zrky64"]
paths = ["crates/ktesio-index/src/sync.rs"]
tags = ["index", "perf"]
subject = "module-edges"
+++

Each file stores the sorted hashes of its identifiers (3+ chars). An edge A -> B with weight w means A mentions w distinct top-level exported names defined in B. Names defined in more than 8 files (AMBIGUOUS = 8), and a short list of generic names (new, get, parse, ...), are ignored. It is language-agnostic and needs no import resolution; precise import graphs per language can replace it later without changing the store.

Below 50,000 files (and on `--full`), edges stay a single full pass when any file changes. From 50,000 files up (when at most a quarter of files changed), sync updates edges incrementally: removing edges touching deleted files, recomputing outgoing edges of changed files, and applying exact weight deltas to untouched files only for exported names whose active definer set changed (including AMBIGUOUS boundary crossings in either direction).

This restates dec-zrky64 with the 50,000-file incremental switch; all matching rules stand.
