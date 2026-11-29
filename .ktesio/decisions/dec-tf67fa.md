+++
id = "dec-tf67fa"
kind = "decision"
title = "Migrate BMAD and SpecKit repos as configured and tracked, keyed by source"
created = "2026-11-29"
supersedes = ["dec-twfvaf"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import"
+++

Import parses the documents in Rust. BMAD folders come from BMAD's config, else _bmad-output/ and docs/. Specs, PRDs, epics and stories become intents with every acN: check (a source AC number is kept, `### FR-n` headings count) and a status-open|in-progress|done|dropped tag from front matter, sprint-status.yaml or SpecKit tasks.md. Checks past 6 KB move to part intents, one per section, that the document's intent depends_on. A dropped document's records are superseded by one decision tagged history. ADRs anywhere, change proposals, course corrections and _bmad/custom become decisions; deferred work becomes intents tagged deferred. source = path[@key[~n]]#hash: same hash skips; a changed or moved file supersedes; a superseded document stays settled. Cleanup removes only what the framework installed and its block in AGENTS.md; a dry run lists tracked files that still mention those paths. Two frameworks need --from. Why: BMAD and SpecKit imports missed configured folders, cut PRDs at 20 checks, kept dropped specs live and deleted a script lint still ran.
