+++
id = "dec-cres4y"
kind = "decision"
title = "Import parses BMAD and SpecKit Markdown in Rust, keyed by source"
created = "2026-11-26"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import"
+++

Sections are split on headings outside code fences. Specs, PRDs, epics, stories become intents with acN: lines from acceptance, criteria and requirement sections (max 20); architecture, ADRs, plans, research and the constitution become decisions by section; answered clarifications decisions, NEEDS CLARIFICATION markers questions; contracts contracts. source = path[@section]#hash: same hash skips, a changed hash supersedes. Cleanup removes scaffolding only. Why: migration must be cheap and repeatable while a team moves over.
