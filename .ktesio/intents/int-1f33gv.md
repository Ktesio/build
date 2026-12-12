+++
id = "int-1f33gv"
kind = "intent"
title = "Repo file reads stay inside the repo and stop at a size"
created = "2026-12-12"
paths = ["crates/ktesio-model/src/util.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-guard/src/route.rs"]
tags = ["index"]
+++

A cloned repo decides what its paths point at. The index sync, the record store and plan's sizing read repo files by following symlinks, and stat sizes say nothing of a device: `/dev/zero` reports 0 bytes, passes `max_file_kb` and is read until memory runs out. A committed `src/a.rs -> /dev/zero`, or a record linked to it, made `sync`, `status` and the MCP server read without end; `x.py -> ~/.aws/credentials` was indexed and served by `pack` and `recall`.
- ac1: sync, record loading and plan's file sizing read only regular files: a symlink is followed only when it resolves inside the repo root, and a device, FIFO or folder is never opened.
- ac2: each such read is bounded: sync by `max_file_kb`, a record file by 256 KiB, plan's text match by 32 MiB.
- ac3: a refused file leaves the index (what an earlier sync read through it goes), and a refused or unreadable record file, or a kind folder linked out of the repo, is listed in `status`'s `invalid` instead of failing the load.
