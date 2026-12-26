+++
id = "dec-vnd18y"
kind = "decision"
title = "Keep cache diagnostics and open questions local to their checkout"
created = "2026-12-26"
links = ["implements:int-bz39sc"]
paths = ["crates/ktesio-store/src/lib.rs"]
subject = "cache-diagnostics"
+++

Different workers can open different checkouts before reporting a disk error. Keep the last opened cache path per thread so the free-space probe cannot report another worker’s disk or attempt a diagnostic write to an unrelated project. Omit space when no local path is known. Exclude pending questions when seeding another worktree, as for the tasks they gate.
