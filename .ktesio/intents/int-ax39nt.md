+++
id = "int-ax39nt"
kind = "intent"
title = "Crash-safe locks, scans and bulk writes in records and plan"
created = "2026-12-12"
paths = ["crates/ktesio-model/src", "crates/ktesio-store/src", "crates/ktesio-cli/src/restate.rs", "crates/ktesio-cli/src/digest.rs", "crates/ktesio-guard/src"]
tags = ["records"]
+++

One lane intent for all E items: crash-safe OS locks (MSRV raised for File::try_lock), restate under the moves lock, blob-cached revision scans, bulk restate without re-parsing, bounded team learned files, a shorter plan write transaction, one-pass assumption rollbacks. For anyone whose ktb crashed while holding a lock, writes records in bulk, or syncs a large repo with status moves. One acceptance check per item.

Out of scope: locks for the run loop and goal state (their own items reuse the lock helper), per-entry reuse when records are loaded.

ac1: a ktb killed with SIGKILL while it holds `.ktesio/cache/moves.lock` or `vet.lock` leaves nothing to clean up: the next writer takes the lock at once, never after a 30 s wait or an error; the lock file is never deleted, and CI builds the workspace with the minimum Rust that Cargo.toml declares.
ac2: `ktb record intent --supersedes X` reads and restates X under the moves lock, so a status move written meanwhile ends in an error, never a second live successor of X.
ac3: revision and staged scans that sync and verify run for status moves read cached blobs and grep only the missing ones, with results identical to a full grep.
ac4: restating 100 of 300 intents in one bulk write parses records about 400 times, not about 35,000.
ac5: a committed team learned file with a huge count, an oversized body or a FIFO is skipped and named in plan's reply, and plan still succeeds.
ac6: plan computes each task's signals before its write transaction, so the transaction holds only routing arithmetic and inserts.
ac7: digest counts the rollbacks of every active assumption in one git log pass, not one full-history walk per assumption.
