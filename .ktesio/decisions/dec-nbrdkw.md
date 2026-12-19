+++
id = "dec-nbrdkw"
kind = "decision"
title = "Keep binary updates usable without installing a verifier CLI"
created = "2026-12-19"
links = ["implements:int-6ety37", "touches:int-9fskdp", "depends_on:dec-m3bbm1"]
paths = ["crates/ktesio-cli/src/update.rs"]
tags = ["update"]
subject = "updater-verifier-prerequisites"
+++

Offline verification with gh 2.106.0 returned the same result as a signed-in check of v0.0.36. This removes the login requirement, but existing binary installations may have no gh. The offline fixtures are a conformance test. Keep runtime enforcement open until those installations can verify the same policy without installing an additional CLI.

Keep the checksum check and the current publishing workflow. A future design must verify the release identity and archive before extraction or execution and fail closed on missing, unverifiable or inconsistent proof. Measure the installed binary size, root rotation and recovery before adoption.
