---
name: ktb-migrate
description: "Switch from BMAD or SpecKit to Ktesio Build or import existing specs, stories, PRDs, architecture notes and clarifications as records."
---

# ktb-migrate

Follow `ktb-workflow` for current scope, grouped questions, controlled writes and tracker reconciliation.

Rust imports without model calls or deleting documents. Preview even after an earlier migration. Newer ktb may read more.

1. Run `ktb import --dry-run --json`. For `behind`, ask the user to pull from upstream first. For `newer`, the repo used a newer ktb. Ask them to update first (`ktb update` or the mise pin). In either case use `--force` only with user approval. If exit 2 names both frameworks, ask which is live and pass `--from bmad` or `--from speckit`. Repeat `--only PATH` to select documents.
   Summarise `counts` and `by_type` in one line. Flag odd `folders`, `tracker` keys without files or vice versa, `skipped`, `stale`, `kept` and `unpinned` (commit first or use `--source-ref`).
2. Show `statuses.unmatched` (words outside configured `[[status]]`, no status tag) and `statuses.adopted` (first BMAD import without `[[status]]` writes these to ktesio.toml, `needs_ktb` means older ktb refuses the repo). Define `[[status]]` first for custom statuses or aliases instead of adoption. `--no-statuses` keeps the built-in four.
3. Run `ktb import --json`. Each record keeps a `source` link. Reruns skip unchanged sources and supersede changes.
   - Specs, PRDs, epics and stories become intents with every `acN:` (source numbers kept) and a `status-*` tag. Long sets of checks split into `part` intents the parent depends on. One `history` decision supersedes dropped documents.
   - Deferred entries become `deferred` intents, done if closed (`RESOLVED` or a `resolved: <what> <date>` line).
   - Architecture, ADRs, plans, research, constitution, change proposals, course corrections, `_bmad/custom` overrides and answered clarifications become decisions. Open clarifications become questions and API contracts become contracts.
4. Run `ktb check --json`. Send `dropped` findings (source rejected or superseded without replacement) to ktb-check.
5. Check the two key intents with `ktb recall <id> --full`. Ask before superseding `stale` records. If checks went missing, supersede the intent with all checks written out.
6. Optional cleanup removes only scaffolding and the framework's AGENTS.md or CLAUDE.md block (`rules_block`), never specs, docs or `kept` folders. Run `ktb import --cleanup --dry-run --json`. Show `references` to removed paths in tracked files (scripts, CI) and fix or drop those uses first. Only with user approval run `ktb import --cleanup --json`.
7. If `ktb doctor --json` still reports `rules conflict` (no cleanup or missing end marker), Ktesio Build defers to the named file's framework block. Ask before removing the framework block. Only with consent, delete it from start to end marker and run `ktb init`. If the end is unclear, stop and ask.

`matched` keeps hand-written intents for:
- epics.md stories named by `ref` or sharing a title word with an intent whose title starts with `N.M:` or `KEY-N.M:`. The epic depends on them.
- PRD parts with `FR-n` opening the intent title and `ref` naming the PRD.
- Deferred entries whose ledger and bold lead appear in `ref` or body.

Retire prior imported copies with one `ktb record decision --tag history`, one `--supersedes ID` per copy. The next import redirects epics to hand-written intents.

Reply in 6 lines max with counts by kind, questions, check result and next step `/ktb-build <intent id>`.
