+++
id = "dec-vtg0gp"
kind = "decision"
title = "A pause is not an attempt; an assumption a slice would exhaust is asked up front"
created = "2026-11-26"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["guard"]
subject = "leash-pause"
+++

When a task builds on an assumption whose leash is spent, verify returns next=pause before running anything and stores no outcome, and run checks the same before spending tokens. plan turns a costly assumed call into an ask when more tasks in the slice build on it than its leash allows, since the pause would be certain. Found by the M3 benchmark: a 3-task slice with a leash-2 assumption always paused on task 3.
