+++
id = "int-b343qv"
kind = "intent"
title = "Import leaves a PRD's parts to the intents a hand split recorded"
created = "2026-12-01"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A repo that split its PRD by hand (a parent intent and one child per requirement, each with a `ref` naming the PRD) got one new part per requirement on re-import: 62 copies of its children, linked from nothing live, since the PRD's own record stayed settled under the hand parent. (#122)

ac1: a part of a document is not imported when live intents recorded by hand, whose `ref` names the document, hold the requirement id its heading opens with (`FR-12`); the reply lists each in `matched` and the document's intent depends on them.
ac2: a part whose heading has no id but names non-functional requirements (NFRs) or success measures is left the same way to the hand intents whose titles name the same and hold no requirement id.
ac3: when new parts are written for a document whose record an intent recorded by hand superseded, that live intent is restated to depend on them, keeping its title, body, tags, `ref` and links.
ac4: a part whose place holds a live imported record, or that no hand intent for its document stands for, is imported as before.
