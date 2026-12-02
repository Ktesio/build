+++
id = "dec-54jp9f"
kind = "decision"
title = "A PRD part goes to the hand intents that open with its requirement id"
created = "2026-12-01"
links = ["implements:int-b343qv", "depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-hand-prd-parts"
+++

A PRD's part is left to the live intents recorded by hand whose `ref` names the PRD and whose title, after the PRD's title, opens with the requirement id the part's heading opens with; a heading with no id that names NFRs or success measures goes to the ones that name the same and hold no id. They are listed in `matched` and the PRD's intent depends on them, as for an epic's stories. A part an earlier import wrote keeps its record. When the PRD's own record was superseded by a hand intent, the PRD stays settled, its other parts are imported, and that intent is restated to depend on them with all else kept. Why: a hand split came back as 62 duplicate parts that nothing live linked. Not chosen: an id anywhere in the title (`FR-32 … FR-3's`), or keeping a settled PRD's new parts out.
