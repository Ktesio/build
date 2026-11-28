+++
id = "dec-twfvaf"
kind = "decision"
title = "Import reads BMAD and SpecKit as configured and tracked, keyed by source"
created = "2026-11-28"
supersedes = ["dec-cres4y"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import"
+++

BMAD folders come from BMAD's own config (output_folder, planning_artifacts, implementation_artifacts; v4 devStoryLocation), else _bmad-output/, plus docs/. Specs, PRDs, epics and stories become intents with up to 20 acN: checks from list items (wrapped lines joined), AC sub-headings, bold AC paragraphs and Given paragraphs under acceptance-like headings or bold labels. Build state is a status-open|in-progress|done|dropped tag: the file's front matter or Status line, else sprint-status.yaml keys (file stems) or SpecKit tasks.md checkboxes. Untracked files in story folders are imported only if they read like stories. ADRs come from any adr/decisions folder; only full supersession links records. Change proposals and course corrections are one decision each (summary, approach, decisions, approval); deferred-work entries are intents tagged deferred, not questions, so a long ledger does not flood the digest; _bmad/custom tables are decisions. source = path[@key[~n]]#hash: same hash skips, a changed hash or a moved file supersedes (a file-name-only move match also needs the same title), and a document whose records another document superseded stays settled. Cleanup removes only _config, BMAD's config files and folders its install manifest fully lists (no manifest: only module folders), and keeps _bmad/custom and anything else. Two frameworks without --from is an error naming both. Why: a BMAD 6 repo's import found nothing in a configured folder and lost checks, state and its binding ADRs.
