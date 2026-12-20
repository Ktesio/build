+++
id = "dec-cteh4v"
kind = "decision"
title = "Separate working citations from committed checks on an open plan"
created = "2026-12-20"
links = ["implements:int-y08bmz"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-guard/src/lib.rs"]
subject = "pending-verify-status"
+++

Keep the tracked citation count. For an open plan, compare it with HEAD and trailer claims before marking the intent and its parents complete. An OS lock per planned task lets concurrent status readers see verification without a lasting running flag after a crash. Never store completion in the lock. A committed citation still counts in a fresh clone.
