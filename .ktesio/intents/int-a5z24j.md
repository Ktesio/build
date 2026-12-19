+++
id = "int-a5z24j"
kind = "intent"
title = "Count tracked documentation and asset globs in drift checks"
created = "2026-12-19"
paths = ["crates/ktesio-verify/src/check.rs", "crates/ktesio-cli/tests/tracked_globs.rs"]
+++

A glob over tracked Markdown or assets could report gone because the index skips them. Fall back to a single lazy Git listing for unresolved globs.

ac1: Match tracked Markdown and binary assets with the existing glob semantics. Empty folders, deletions, untracked ignored files and genuine missing paths stay visible as appropriate.
ac2: Cover Git failure without a false confirmation. Share the listing across unresolved globs and leave literal handling intact.
