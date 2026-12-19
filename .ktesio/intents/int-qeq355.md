+++
id = "int-qeq355"
kind = "intent"
title = "Freeze independent retrieval and task quality holdouts before tuning context packs"
created = "2026-12-19"
paths = ["scripts/bench-holdout.py", "scripts/bench-holdout.json"]
+++

File matches alone cannot show whether a task pack retains its mandatory checks, decisions and exclusions. Measure them separately without changing the existing pin or release thresholds.

ac1: Freeze twelve fresh recall questions spanning multiple record kinds and twelve planned tasks in Rust and non-Rust repositories, including rewritten requirements. Keep original holdouts and floors.
ac2: For every tier, report mandatory decisions, exclusions, checks, symbols, duplicate text, file rank and tokens. Distinguish model off from default. Add a separate CI report with elapsed time and offline tests.
