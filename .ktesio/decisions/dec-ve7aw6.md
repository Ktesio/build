+++
id = "dec-ve7aw6"
kind = "decision"
title = "Measure task evidence on frozen synthetic repositories separately from the pinned recall floors"
created = "2026-12-19"
links = ["implements:int-qeq355", "depends_on:dec-6stnxt", "depends_on:dec-dzf49q"]
paths = ["scripts/bench-holdout.json", "scripts/bench-holdout.py"]
tags = ["bench", "search"]
+++

Freeze the independent questions, targets, planned tasks and rewritten checks before measuring. The SHA-256 of scripts/bench-holdout.json is 95b5fa362fac422e3660a4afb471567ddf417f4ffac2d3f0cce2ee66ee1e98de. Build isolated Rust and Python Git repositories with fixed records, dates and source modules. Each module has the target function and the same number of numbered field accessors. Use the live intent for each plan with any replaced requirement present as a superseded record. Keep the question text out of the index.

Report recall rank and the evidence actually returned for each task id in each tier. Count decision text, exclusions, check commands, current acceptance text, stale requirements and symbol signatures independently of file rank. Count repeated nonempty lines after normalizing whitespace and acceptance labels so the same check in the task and the intent counts as repeated text. A truncated record can retain its id while losing the instruction.

Use only the cached default model or explicitly disable embeddings. Refuse an unexpected sync model. Misses are observations with no floor. Keep the original suite and gates unchanged and store only aggregate figures in the existing CI report.
