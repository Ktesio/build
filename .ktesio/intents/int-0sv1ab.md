+++
id = "int-0sv1ab"
kind = "intent"
title = "Close the migration gaps: lost checks, live dropped specs, unsafe cleanup"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

A migration session lost PRD checks, got dropped specs as live records and a cleanup that broke scripts.
ac1: import keeps every check, reads `### FR-n` headings and keeps source numbers (AC0 stays ac0).
ac2: a document whose checks pass 6 KB becomes part intents its parent depends on.
ac3: a dropped document arrives superseded by one history decision, and check warns on an active record tagged dropped.
ac4: cleanup removes the BMAD or SpecKit block from AGENTS.md, and init hints a layout only before an import.
ac5: an import dry run lists tracked files that mention a path cleanup removes.
ac6: the tool server says when the framework block went, and its instructions hold either way.
ac7: verify fails a task that removed the managed AGENTS.md block.
