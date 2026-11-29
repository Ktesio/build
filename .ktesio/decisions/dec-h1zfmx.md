+++
id = "dec-h1zfmx"
kind = "decision"
title = "Retry the WAL switch on busy"
created = "2026-11-29"
links = ["implements:int-arhy45"]
paths = ["crates/ktesio-store/src/lib.rs"]
+++

`PRAGMA journal_mode=WAL` on a new cache answers busy at once, ignoring the 10 s busy timeout, while another connection has it open. `Store::open` retries that one pragma every 5 ms for up to 10 s. The schema rebuild runs in an immediate transaction and checks the schema again inside it, so the second opener waits and skips a rebuild already done.
