+++
id = "int-ztnfhj"
kind = "intent"
title = "check flags a live intent titled SUPERSEDED or NOT PURSUED"
created = "2026-11-30"
paths = ["crates/ktesio-verify/src/check.rs", "crates/ktesio-model/src/util.rs"]
tags = ["check"]
+++

A hand-written intent titled `Story 8.4 ... — SUPERSEDED`, tagged `status-open`, stayed live after import.
ac1: `check` warns `dropped` about an active, non-history intent whose title has a story heading's drop mark; the warning names the id, the title and the mark.
ac2: no finding for `Cancel an order` or `Sync (Deprecated API)`, and a single finding for an intent also tagged `status-dropped`.
