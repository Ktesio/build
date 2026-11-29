---
title: "Migrate from BMAD or SpecKit"
description: "How ktb import turns BMAD and SpecKit documents into records, what maps to what, and how to preview, re-import and clean up."
weight: 48
extra:
  group: "guides"
---

`ktb import` turns the specs, stories and decisions a BMAD or SpecKit repo already has into Ktesio Build records. Read this page before you move such a repo over, or when an imported record looks wrong.

Import runs in Rust and costs no model tokens. It never deletes a document.

```sh
ktb import --dry-run     # preview: what would be written
ktb import               # write the records
ktb check                # look for dropped or changed sources
```

## What import reads

- **SpecKit:** `.specify/` and `specs/*/`.
- **BMAD:** the folders BMAD's own config names, plus `docs/`. The keys are `output_folder`, `planning_artifacts` and `implementation_artifacts` in `_bmad/bmm/config.yaml`, `_bmad/config.toml` or `_bmad/core/config.yaml`, and `devStoryLocation` in v4's `.bmad-core/core-config.yaml`. With no config, import reads `_bmad-output/`.

When the config names no folder, as after `--cleanup` removed it, import also reads the folders its live BMAD records came from. A later edit to a story still reaches its record that way.

The reply's `folders` lists what was read, and `ktb doctor` shows the folders the config resolves to.

When a repo has both frameworks, `ktb import` without `--from` exits 2 and names each with its counts and newest date. Pass `--from bmad` or `--from speckit` to pick the live one.

## What maps to what

| Source documents | Become |
| --- | --- |
| specs, PRDs, epics, stories | intents with `acN:` checks |
| BMAD deferred-work entries | intents tagged `deferred` |
| architecture, ADRs, plans, research, the constitution | decisions |
| BMAD change proposals and course corrections | one decision each |
| `_bmad/custom/*.toml` overrides | one decision per table |
| answered clarifications | decisions |
| `[NEEDS CLARIFICATION]` markers | questions |
| API contracts | contracts |

The reply counts the records by kind in `counts` and by source type in `by_type`. [Records](@/docs/records.md) describes each kind.

### Acceptance checks

Checks come from these places, under acceptance, criteria, requirement, success and outcome headings or bold labels such as `**Acceptance Scenarios**:`:

- list items;
- `AC1 …` sub-headings;
- `**AC1 — …**` paragraphs;
- `Given …` paragraphs.

Wrapped lines stay with their item. `### FR-1 …` requirement headings (also `NFR`, `REQ` and `SC`) are checks too: the heading and its first paragraph.

Every check is kept, and a source `AC<n>` keeps its number, so `AC0` is `ac0`. A check over 240 characters is cut and names its line.

### Large documents

A record's body holds 8 KB. When a document's checks would take its intent past 6 KB, each section that holds checks becomes an intent of its own, tagged `part`, and the document's intent `depends_on` them. A requirement heading is one section. `ktb status` then walks the parts in order. A check without a source number is numbered from `ac1` within its part.

### Build state

The state of a story or spec becomes a status tag:

| Tag | From a status that starts with |
| --- | --- |
| `status-open` | backlog, ready, todo, draft, planned, proposed, open, new, not started, pending, approved or accepted |
| `status-in-progress` | review, in progress, wip, started, active, implementing or doing |
| `status-on-hold` | hold, on hold, blocked, paused or parked |
| `status-done` | done, complete, closed, merged, shipped, released, implemented or delivered |
| `status-dropped` | superseded, cancelled, withdrawn, rejected, obsolete, retired, dropped, abandoned or deprecated |

A status word that matches none of these gives no tag. The state comes from the file's YAML front matter or its `Status:` line, else from BMAD's `sprint-status.yaml` (keyed by file name) or SpecKit's `tasks.md` checkboxes. `ktb status` reads the tag: a done story is done, and a held one is never `next`. See [Intent states](@/docs/status.md#intent-states). `ktb recall ID --full` shows a record's tags.

### ADRs

ADRs are read from any `adr`, `adrs`, `decisions` or `decision-records` folder. `Status: Superseded by ADR 0004`, or a `Supersedes:` line that names only ADRs, links the records. A partial one ("ADR 0001 only for X") stays as text. An ADR superseded by a later one stays superseded on every re-import.

### Dropped documents

A spec, PRD or story whose status says superseded, cancelled, rejected, deprecated or the like arrives as history. One decision tagged `history` supersedes its intent and everything imported with it. For SpecKit that is the feature's plan, research, data model and contracts. So `recall`, packs and `status` leave them out.

Mark the document live again and the next import brings it back. `ktb check` warns with a `dropped` finding about any other active record whose status tag says the same, such as a rejected ADR.

### Story folders

A file the tracker does not list is imported only if it reads like a story: it has a `Story` heading or acceptance criteria. The reply lists what needs a look:

| Field | Holds |
| --- | --- |
| `skipped` | files in story folders that are not stories, such as reviews and runbooks |
| `tracker` | how `sprint-status.yaml` matched the story files: keys without a file, and story files without a key |
| `stale` | records an earlier import made from a file that is now skipped, or from a section its file no longer has. Supersede or drop them by hand |

## Preview an import

`ktb import --dry-run` reads everything and writes nothing. The reply has the same fields as a real import, so you can check `counts`, `by_type`, `folders`, `skipped` and `stale` first.

## Re-import and sources

Each record keeps its `source`: the file, the section and a content hash. A re-import skips what it already has and supersedes what changed. So you can keep editing the documents and run `ktb import` again.

- **Symlinks:** the path in `source` is the file's real path in the repo. A document read through a symlink (a `_bmad-output` link to `docs/_bmad`, say) is recorded where git holds it, and the reply's `links` names each symlink as `name -> real path`. A link that leads out of the repo has no such path. Its records keep the link's name, and `links` says `(outside the repo)`.
- **Moved files:** a file that moved, through a renamed output folder or a removed symlink, supersedes its old record too. A match on the file name alone also needs the same title. If that old record was already superseded, the document stays settled under its new path and is not imported again.
- **Records you replaced:** a record that supersedes an imported one keeps its `source`, so the next import reads it as that document's record. See [Superseding](@/docs/records.md#superseding).

Between imports, a record keeps the text it was imported with. `ktb check` reads the documents again the same way, writing nothing, and warns `source-changed` for each one whose records no longer match it. The finding names the records and the `ktb import --from ...` that supersedes them. It is one finding per document, in both scopes, and a document or section that no longer exists gives none. `ktb digest` lists it with its other drift lines.

## Clean up the old framework

Cleanup is optional. `ktb import --cleanup` removes only two things:

- the framework's scaffolding: its agents, commands and templates. For BMAD that is, under `_bmad/`, the `_config/` folder, BMAD's config files and the folders whose files its install manifest lists. With no manifest, it is only BMAD's module folders;
- the framework's own block in `AGENTS.md` or `CLAUDE.md`.

It never removes specs, docs, `_bmad/custom/` or anything else. Those are reported as `kept`.

Preview it first:

```sh
ktb import --cleanup --dry-run
```

The dry run and the cleanup itself list `references`: tracked files outside the scaffolding that still mention a path it removes, such as a `package.json` script or a CI step. Code and config come before Markdown. Fix or drop those uses before you clean up.

## The rules block while the old framework is there

BMAD and SpecKit each keep a workflow block in `AGENTS.md` or `CLAUDE.md`: `<!-- bmad:context -->` or `<!-- SPECKIT START -->`. While that block is there, the old framework stays in charge:

- `ktb init` writes a Ktesio Build block that defers to it. Where the two disagree, the old block wins.
- The MCP instructions say the same.
- `ktb doctor` shows a `rules conflict` row.
- The `status`, `pack` and `recall` tools work alongside it.

`ktb import --cleanup` removes the old block and rewrites the Ktesio Build block with the normal rules. The reply's `rules_block` names the files.

A block with no end marker is left alone and named in `rules_open`. Delete it by hand, then run `ktb init`.

A session that started under the old block is told in its next tool reply, and in every `status` after it, since a host reads the instructions only once. Restart the session to load the new rules.

`ktb init` hints at a BMAD or SpecKit layout only until it is imported. Afterwards, `ktb verify` fails a task that removed the Ktesio Build block from `AGENTS.md`.

## The ktb-migrate skill

The `ktb-migrate` skill runs these steps for you in the agent, and asks before anything that needs a person:

1. It previews with `ktb import --dry-run`. If the repo has both frameworks, it asks which one is live.
2. It runs the import and summarises the counts.
3. It runs `ktb check` and resolves the findings.
4. It spot-checks the two most important intents with `ktb recall <id> --full`.
5. It offers the cleanup, shows you `references`, and runs it only with your yes.
6. If `ktb doctor` still shows `rules conflict`, it removes the old block with your yes and runs `ktb init`.

It ends with the next step: `/ktb-build <intent id>`.
