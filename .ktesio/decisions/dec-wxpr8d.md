+++
id = "dec-wxpr8d"
kind = "decision"
title = "Crash-safe OS file locks, and Rust 1.90 as the minimum"
created = "2026-12-12"
links = ["implements:int-ax39nt"]
paths = ["crates/ktesio-model/src/lock.rs", "crates/ktesio-store/src/lib.rs", "Cargo.toml", ".github/workflows/ci.yml"]
tags = ["release"]
+++

Islam decided on 2026-12-12 how ktb gets a crash-safe lock: raise `rust-version` from 1.85 and use `File::try_lock`, with a CI check of the minimum.

`ktesio_model::lock_file(path, wait)` opens, creating it when missing, a lock file that is never deleted and takes the OS lock on it with `File::try_lock`, trying again every 20 ms for up to `wait`; it answers `None` when the wait runs out. The OS lets go of the lock when its holder exits, however it exits (an abort, `kill -9`), so no lock is judged stale by its age, and a file dated in the future can't wedge every writer. The holder writes its pid for messages: into the lock file on unix, into `<file>.pid` on Windows, where others can't read a locked file. A lock file that is a symlink is refused. `.ktesio/cache/moves.lock` (30 s wait) and the cache's `vet.lock` (10 s wait) use it, replacing the create-new files with an age takeover; for `vet.lock` this replaces the mechanics dec-46j2em names and the rest of that record stands. The run lock and goal state reuse the same helper.

Minimum Rust: `File::try_lock` needs 1.89, but the locked dependency tree already needs 1.90 (tree-sitter 0.27.2 and tree-sitter-language 0.1.9 declare it, and cargo refuses them on 1.89), so `rust-version` is 1.90, the lowest that builds. CI's `msrv` job runs `cargo check --locked --workspace --all-targets` on 1.90. Raise the two together. The raise turned on clippy lints that suggest newer std (let chains for nested `if let`, `as_chunks`, `is_multiple_of`; 41 sites in 22 files); `[workspace.lints.clippy]` allows them until one change adopts them across the workspace, so this change stays out of files other work has in flight.

A ktb from before this change in the same work tree sees the kept file as held: it waits, then takes over a file older than its old stale limit. Run one version per work tree.

Not chosen: create-new files with an age takeover (a crash left the file behind, a future mtime was never stale, two waiters raced on the remove); a pid liveness check (pids are reused, and no portable check exists without a dependency); a lock crate, for what std now has.
