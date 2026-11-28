+++
id = "dec-twfvaf"
kind = "decision"
title = "Migrate BMAD and SpecKit repos as configured and tracked, keyed by source"
created = "2026-11-28"
supersedes = ["dec-cres4y"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import"
+++

Import parses the documents in Rust. BMAD folders come from BMAD's config, else _bmad-output/ and docs/. Specs, PRDs, epics and stories become intents with up to 20 acN: checks and a status-open|in-progress|done|dropped tag from front matter, sprint-status.yaml or SpecKit tasks.md. ADRs anywhere, change proposals, course corrections and _bmad/custom become decisions; deferred work becomes intents tagged deferred. source = path[@key[~n]]#hash: same hash skips; a changed or moved file supersedes; a superseded document stays settled. Cleanup removes only what the framework installed. Two frameworks need --from. Why: a BMAD 6 repo's import missed its configured folders and lost checks, build state and binding ADRs.
