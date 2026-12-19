+++
id = "int-07m5bx"
kind = "intent"
title = "Match stale import advisories by normalized repo-relative source"
created = "2026-12-19"
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/tests/import_stale_paths.rs"]
+++

A skipped story can share a basename with a live one elsewhere. Use full normalized source locations to identify stale sources and preserve section and moved-file handling.

ac1: With identical basenames, skipped and live paths are distinguished. Include --only and dry-run parity.
ac2: Keep removed section and move behavior under dec-kkf3wf, reuse existing paths and measure a large unchanged reimport.
