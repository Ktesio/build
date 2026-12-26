+++
id = "int-jqm6yp"
kind = "intent"
title = "Interactive dashboard (ktb ui), cross-repo shared memory, and auto team routing calibration"
created = "2026-12-23"
paths = ["crates/ktesio-cli/src/ui.rs", "crates/ktesio-model/src/config.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
+++

Give teams visibility over intents, decisions, drift, and cost trends, let organizations share decisions and contracts across repositories, and eliminate cold-start routing retries on fresh clones. For teams managing multiple repos and releases.

Out of scope: bundling heavy web frameworks or TUI crates that bloat binary size, or requiring an always-on cloud server.

ac1: `ktb ui` provides an interactive terminal view and `--html` self-contained single-file dashboard showing [[status]] kanban columns, decision lineage, open assumptions, drift findings, and `ktb report` cost trends.
ac2: `[memory] shared = [...]` in ktesio.toml lets `recall`, `pack`, and `check` read read-only shared org decisions, contracts, and lessons from configured local paths with explicit provenance labels and no writes into shared paths.
ac3: `[team] auto_share = true` automatically exports sanitized routing outcomes and applies cross-language/tier priors to reduce cold-start retries without merge conflicts.
