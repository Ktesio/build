+++
id = "dec-gawjcc"
kind = "decision"
title = "Tie workflow gates to reviewed evidence and keep recovery bounded"
created = "2026-12-31"
links = ["implements:int-act5c8"]
paths = ["crates/ktesio-cli/src/workflow.rs"]
subject = "outcome-progress"
+++

Elapsed time, repeated missed stages and prerequisite merges should trigger review. An operator can acknowledge a stall for one action. Only distinct outcome evidence advances the clock. Keep existing verification commands and approval limits, with additional checks for live operations. Estimates and offline replay never authorize a dispatch or count as achieved savings. Never infer actual spend from a token reservation.
