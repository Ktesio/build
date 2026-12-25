+++
id = "int-76wdsa"
kind = "intent"
title = "Citation autofix, reusable GitHub Action, and bidirectional issue tracker sync"
created = "2026-12-23"
paths = ["crates/ktesio-verify/src/citations.rs", "crates/ktesio-cli/src/main.rs", ".github/actions/ktb-check/action.yml"]
+++

Close the loop between Ktesio Build records, CI pull requests, and external issue trackers so teams never maintain citations, PR summaries, or issue statuses by hand. For engineering teams using GitHub PRs and issue trackers.

Out of scope: requiring live network access in tests, or mutating dated/source/keep_citations files.

ac1: `ktb check --fix-citations` (and `--dry-run`) atomically updates stale superseded record IDs in eligible tracked files while respecting keep_citations, dated docs, and source files.
ac2: `ktb check --format markdown` / `ktb digest --format markdown` and a reusable `.github/actions/ktb-check/action.yml` produce a concise PR summary covering intents, AC status, drift findings, and unsettled assumptions.
ac3: `ktb tracker pull|push` syncs `.ktesio/intents/` (`ref:` and `[[status]]`) with GitHub Issues via a pluggable transport (tested completely offline with fixture payloads) without overwriting human prose.
