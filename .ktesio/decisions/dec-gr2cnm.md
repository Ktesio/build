+++
id = "dec-gr2cnm"
kind = "decision"
title = "Zero-dependency ktb ui dashboard, read-only shared org memory, and auto team routing priors"
created = "2026-12-26"
links = ["implements:int-jqm6yp"]
paths = ["crates/ktesio-cli/src/ui.rs", "crates/ktesio-model/src/shared.rs", "crates/ktesio-guard/src/route.rs", "crates/ktesio-guard/src/team.rs"]
tags = ["ui", "memory", "routing"]
+++

Implements Epic 7 with zero added crate dependencies so binary size stays strictly under 28 MB:

1. `ktb ui` (`crates/ktesio-cli/src/ui.rs`): provides a 5-tab interactive ANSI terminal UI (using Unix `stty` raw mode with RAII restore), a `--html [--file PATH]` self-contained single-file HTML/CSS/SVG/JS dashboard (zero external URLs, escaped JSON payload), and `--json` snapshot covering `[[status]]` kanban columns, decision supersedes lineage, open assumptions with `asm_uses`, drift findings, and release cost trends.
2. `[memory] shared = [...]` (`crates/ktesio-model/src/shared.rs`): strictly read-only loader for `Decision`, `Contract`, and `Lesson` records from local paths with `shared:<label>` provenance and zero writes/caches in shared folders. Integrated into `recall` (`RecallItem.provenance`), `pack` (stat-fingerprinted cache invalidation + `[shared:<label>]` sections), and `check` (valid shared links, cross-repo `contradiction` warnings naming provenance, `shared-missing`/`shared-invalid` warnings).
3. `[team] auto_share = true`: adds `lang` to `outcomes` and `team` (lossless SQLite migration preserving existing rows) and `team::Row`, auto-exports per-member sanitized `.ktesio/learned/mbr-*.toml` files on verify (zero merge conflicts), and applies hierarchical routing (`(kind, lang)` -> `(kind, *)` -> team prior `(*, lang)` -> `(*, *)`) to eliminate cold-start retries.
