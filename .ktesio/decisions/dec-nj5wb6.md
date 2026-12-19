+++
id = "dec-nj5wb6"
kind = "decision"
title = "Keep successful Node summaries out of failure groups"
created = "2026-12-19"
links = ["implements:int-3m8q07"]
paths = ["crates/ktesio-verify/src/log.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["digest"]
subject = "digest-node-summaries"
+++

The note saved by verify is the grouping key for digest. Ignore Node summary fields from both the default and TAP reporters, keep nonzero failure counts as fallback and prefer a later assertion when a gate combines suites. Do not edit the command log, verification reply or historical outcomes. A success-only summary is no evidence for a new group.
