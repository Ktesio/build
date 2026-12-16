+++
id = "dec-rcazqd"
kind = "decision"
title = "A stalled download is given up after 30 s, and retries do not multiply its time limit"
created = "2026-12-16"
links = ["implements:int-6215cs", "depends_on:dec-5t0f34", "touches:dec-gf4v41", "touches:dec-5x17c8"]
paths = ["crates/ktesio-embed/src/convert.rs", "crates/ktesio-cli/src/update.rs"]
tags = ["embeddings", "release"]
+++

Every curl that `ktb update` and the full model fetch run gives a try up when it gets under 1 KB/s for 30 s (`--speed-limit 1024 --speed-time 30`), and starts no retry once the time of one try has passed (`--retry-max-time` equal to `--max-time`). A timed-out try counts as a retry case for curl, so three tries of 600 s held a command for 30 minutes a file. Measured with a server that accepts and sends nothing, all times scaled down 100 times: 21.1 s before, 9.1 s with both limits and 6.1 s when the one try uses its whole time.

A retry that starts just in time may still run its full time, so a file takes under twice 600 s. The wait for another ktb's fetch follows from that: two tries times three files and a minute, 61 minutes. It was 31, one file's three tries, so a waiter could give up on a fetch that was still going well. The lock goes with its holder, so a long wait never waits for a dead one.

This replaces only the 31 minutes named in dec-gf4v41 and dec-5x17c8, and adds to the limits of dec-5t0f34; the rest of all three stands. The short fetch of an implicit sync has no retry and 30 s in total, so it needs neither flag.
