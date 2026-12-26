+++
id = "dec-10d8nq"
kind = "decision"
title = "Citation autofix, Markdown CI Action, and prose-preserving GitHub Issues tracker sync"
created = "2026-12-26"
links = ["implements:int-76wdsa"]
paths = ["crates/ktesio-verify/src/citations.rs", "crates/ktesio-verify/src/markdown.rs", "crates/ktesio-cli/src/tracker.rs", ".github/actions/ktb-check/action.yml"]
tags = ["verify", "ci"]
+++

Adds three workflow-closing capabilities without adding crate dependencies or changing MCP tool counts:

1. Citation autofix (`ktb check --fix-citations [--all] [--dry-run]`): shares `eligible_files` with `stale_citations` so `[check] keep_citations`, dated documents/changelogs, imported source/ref documents, `.ktesio/`, symlinks, and binary files are always left untouched, writing replacements atomically via `write_in_repo`.
2. Markdown PR summaries (`ktb check --format markdown`, `ktb digest --format markdown`) and reusable composite action `.github/actions/ktb-check/action.yml` (with no embedded `actions/checkout` so callers keep full credential control): emit raw GFM even when stdout is piped in CI.
3. Bidirectional GitHub Issues sync (`ktb tracker pull|push`): maps `[[status]]` to GitHub issue state + managed status labels via a pluggable `IssueTransport` (`GhApiTransport` using `gh api` and `FixtureTransport` for offline tests). `pull` restates intents via `restate_live` keeping human prose verbatim; `push` sends `IssuePatch { state, labels }` with no `body` field and preserves all unrelated GitHub labels.
