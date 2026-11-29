+++
id = "dec-jknh7p"
kind = "decision"
title = "verify stages a planned task's own paths only; others go to left_out"
created = "2026-11-29"
links = ["implements:int-x69hgp"]
supersedes = ["dec-y07kd5"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-hosts/packages"]
tags = ["verify", "unattended"]
subject = "verify-stage-scope"
+++

Stage only `files` (literal paths, deletions too), already staged paths, and `.ktesio/` entries linking the slice's intent, tasks or assumptions or naming a path under `files`; list the rest in `left_out`. Follow-ups cover done tasks. Kept from dec-y07kd5: pre-slice untracked paths stay out; free text needs `--tracked`; merges unchanged. Unattended: staging, not an `include` argument (schema budget); unlinked records stay out. Why: shared checkouts swept in other sessions' docs and decisions.
