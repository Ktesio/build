+++
id = "dec-taatgs"
kind = "decision"
title = "Reconcile assumption scope when unfinished task paths change"
created = "2026-12-30"
links = ["implements:int-3e37da"]
paths = ["crates/ktesio-guard/src/lib.rs"]
subject = "amended-scope"
+++

Keep previously authored or published assumptions immutable. Only refresh an uncommitted generated scope when its previous paths and origin can be proven. Use the union across dependent tasks and report a correction route when unsafe.
