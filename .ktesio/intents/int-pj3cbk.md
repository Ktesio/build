+++
id = "int-pj3cbk"
kind = "intent"
title = "Group failed npm checks by their underlying diagnostic"
created = "2026-12-19"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/log.rs"]
+++

When a package manager runs a test, its banner and echoed command can hide the actual failure in digest. The grouping key should help find repeated causes across tasks.

Out of scope: altering unrelated commands, adding dependencies or reducing existing safeguards.

ac1: A failing npm script with two distinct assertions and one repeated assertion produces two diagnostic groups with the correct counts, even after a successful retry.
ac2: Ignore script banners, echoes and generic Node boilerplate. Prefer actionable errors and a safe relative source location when available. Bound and redact stored diagnostics.
ac3: Preserve non-Node errors, useful unstructured fallback and empty output behavior. Keep the existing verification reply and log available.
