---
title: "Migrate from BMAD or SpecKit"
description: "How ktb import turns BMAD and SpecKit documents into records, what maps to what, and how to preview, re-import and clean up."
weight: 48
extra:
  group: "guides"
---

`ktb import` turns the specs, stories and decisions a BMAD or SpecKit repo already has into Ktesio Build records. Read this page before you move such a repo over, or when an imported record looks wrong.

Import runs in code, with no model call. It never deletes a document.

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
| BMAD deferred-work entries (list items, and paragraphs that open with bold text) | intents tagged `deferred`. See [Deferred work](#deferred-work) |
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

Wrapped lines stay with their item. A heading or label with the word `NFR` or `NFRs` is an acceptance heading too. An id may end in one lower-case letter (`AC2b`, `AC11a`): that check keeps the id in its text and takes the next free number. `AC4's owners`, and an id followed by a verb such as `is`, `has`, `must` or `wants` (`AC1 is …`), are text that names an AC, not an `AC<n>` id.

A BMAD story file takes its checks from its acceptance criteria only: a heading `Acceptance Criteria`, alone or with a note after a dash, colon, comma or bracket, or `Acceptance` alone, the `AC1 …` headings under it, and `**Acceptance Criteria:**` blocks. A `Tasks & Acceptance` section, task lists, dev notes, review findings and change logs give none. When those criteria carry ids, a paragraph or list item anywhere else in the file whose bold label is an id alone (`**AC11a** — Given …`, `- **AC12.** …`) is a check too, unless that id is one already; `**AC1 is buildable**` is a sentence, not a label. An `AC<n>` or requirement heading's check takes its first paragraph that does not open with a dated bold label such as `**ADDED 2026-08-17**` or `**Amended 2026-09-01:**`, which says where the criterion came from. When the requirement follows such a label in the same paragraph, as in `**AMENDED 2026-08-17 (review, BLOCKER):** The writer …`, the check holds the text after the bold. The label is a capitalised word of three letters or more and an ISO date, then anything up to the bold's end; the document keeps it. PRD and epics requirement headings read the same way. A check an older import wrote with the label keeps its number. An `AC<n>` heading the story withdraws gives no check: its title opens with `Superseded` or `Withdrawn`, opens with a bracketed note that says superseded, withdrawn or kept for the record, or is struck through. A story file without such a heading or block reads as above.

`### FR-1 …` requirement headings (also `NFR`, `REQ` and `SC`) are checks: the heading and its first paragraph. So is each bullet in the requirement's body, as `FR-1: …`, and each quoted `> *(Amended …)*` note, as `FR-1: Amendment: …` with its line. Bullets under a label of notes, such as `**Out of scope:**`, and bullets in a code fence are not checks.

Every check is kept, and a source `AC<n>` keeps its number, so `AC0` is `ac0`. A check is kept whole, however long: a long document moves its checks into more parts instead. Only a check one record could not hold (over 4,000 bytes) is cut and names its line, and the reply counts those in `checks_cut`.

A re-import that rewrites a record keeps that record's numbers, its parts' included: a check whose text matches one of its checks (ignoring case, emphasis, code marks and `(line N)`), or a lettered check whose id opens one of them, keeps that check's number, and any other new check takes a number the record never held. So a check added to a record by hand, or cited as `int-…#acN`, keeps its number when the importer starts reading it. A check that ktb 0.0.16 or earlier cut at 240 bytes keeps its number when it comes back whole.

### Large documents

A record's body holds 8 KB. When a document's checks would take its intent past 6 KB, each section that holds checks becomes an intent of its own, tagged `part`, and the document's intent `depends_on` them. A requirement heading is one section. `ktb status` then walks the parts in order. The parts number their checks as one list: a check without a source number takes the next free number across the document, so no two parts hold the same `acN`. When a re-import fits the checks in fewer parts, the document's intent supersedes the parts it no longer has. A part that another record depends on is left in `stale`. If the checks grow back into parts later, those parts are written as new records.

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

A spec, PRD or story whose status says superseded, cancelled, rejected, deprecated, not pursued or the like arrives as history. One decision tagged `history` supersedes its intent and everything imported with it. For SpecKit that is the feature's plan, research, data model and contracts. So `recall`, packs and `status` leave them out.

Mark the document live again and the next import brings it back. That holds only for the import's own `Dropped:` decision. Imported records that a decision you wrote supersedes, tagged `history` or not, stay settled, even when their document reads live again: a re-import leaves them `same` and writes no new parts or `Dropped:` decision for their document. `ktb check` warns with a `dropped` finding about any other active record whose status tag says the same, such as a rejected ADR. It warns the same way about an active intent whose title marks it given up, by the rules for a story heading, such as `Story 8.4: Points — SUPERSEDED`. The mark is read after a deferred entry's `Deferred: ` prefix too, as in `Deferred: HANDED TO 12.6`. An intent that is done gets neither warning.

### Deferred work

A BMAD deferred-work entry becomes an intent tagged `deferred`. A paragraph is not an entry when its bold lead names the list after it by a range, as `**NITS — N1..N6**` does before `- **N1** …`: the list items are the entries.

An entry that groups several items becomes one intent per item: one per nested bullet, at the shallowest depth, under a list entry that is a bold label alone, such as `- **Review follow-ups:**`; else one per `summary:` line when it has two or more (each with the lines up to the next, after the lines they share, such as `source_spec:`). Items written as a loose list, with blank lines between, are not split. Each item has its own state. The first keeps the entry's key; status lines after the last item go with the last.

What follows an entry after a blank line is still the entry's: an indented paragraph under a list entry, and a paragraph at the margin that opens with a status word and an ISO date (`RESOLVED`, `CLOSED`, `LANDED`, `APPLIED`, `DONE`, `FIXED`, `MERGED`, `SHIPPED`, `BUILT`, `DEPLOYED`, `SETTLED`, `UPDATED`, `CORRECTED`, `AMENDED`, `REOPENED`, `CHARTERED`, `MOVED`, `SUPERSEDED` or `DROPPED`), bold or not (`**RESOLVED 2026-11-16:**`, `**RESOLVED** 2026-11-16`), up to the next entry. So a bold paragraph written that way is a status line, not an entry of its own (a record an earlier import made of it is listed in `stale`), and a line such as `DONE 2026-11-01: everything above` closes only the entry right before it. Such a line before a section's first entry belongs to none: the reply lists it in `orphans` as `path:line: text`.

An entry links the spec, story or PRD it was deferred from as `touches:<id>`: the document its `source_spec:` names by path, else the one document its section heading names, by file name (`code review of spec-cart.md`) or story number (`HACR-12.2 build`). A heading that names two, or a `source_spec:` that names no imported document, links none. `ktb recall --from <story id>` then lists the story's deferrals. A `touches` link does not make the deferral wait on its story, as `depends_on` would.

An entry's state comes from the entry itself:

- **Done:** the entry is struck through, or holds `CLOSED`, `RESOLVED`, `LANDED` or ✅. `APPLIED` in capitals and `not deferred` close it too when a bracket, dash or comma sets them off, as in `(APPLIED in 6.3, not deferred)`. A phrase such as `NOT APPLIED` does not, nor a mark whose own sentence keeps part of the entry open, as in `RESOLVED for 13.3; it stays open for 13.5` (`stays open`, `remains open`, `still open`, `left open`, `open for`).
- **Done, by a line:** a line of the entry opens with the label `resolved:` in any case, after a list marker or emphasis, and says what landed with an ISO date on it or the lines that carry it on, up to a blank line, a list marker or another `key:` label: `resolved: story 4-3 capped them (PR #12) 2026-09-22`. `**Resolved 2026-11-14 by the 24-3 build:**` counts too, and at the margin under a paragraph entry it is that entry's status line. A longer label (`resolved-in-part:`), a `resolved:` with no date, only a date, a date to come or one inside a path, one that opens with `no`, `not`, `once`, `when`, `until` or `pending`, one inside a sentence, and one whose own sentence keeps part open, as above, do not. In an entry split into items, the line closes the item it sits under; after a blank line, the last item, as a status line does.
- **History:** the title's mark says the work was given up or moved elsewhere, such as `SUPERSEDED …` or `MOVED to 6.9`. The entry arrives as a dropped story does, superseded by its own `history` decision. This mark wins over a done marker.

A re-import does not reopen closed work. When the ledger marks an entry given up and its record is already done, the record stays as it is. A record tagged `status-dropped` gets only the `history` decision. An open one is superseded as before.

An entry is known by its opening: the first sentence of its first line, or its `source_spec:` line with the first sentence of its `summary:`. Entries inserted, moved or removed around it leave its record alone; only entries that open the same are told apart by their order. A line added anywhere in an entry is a change. Its record holds the entry whole up to 1,800 bytes; a longer one keeps its first 1,200 bytes, its last 500, and every dated status line between them, and names the ledger for the rest. A dated status line opens a line or sentence with a capitalised word and an ISO date (`UPDATED 2026-11-12 …`, `**BUILT 2026-09-01 in …**`) and runs to the next one; up to 4,000 bytes of them are kept, the latest that fit. A record cut the older way keeps its text until its entry changes. A section headed `Deferred from: …` gives its heading as the entry's `Deferred from:` line.

Records that ktb 0.0.18 or earlier keyed by position are found again by what they hold. One whose entry reads as it did stays `same` under its id. One whose entry changed, or ran past the 600 bytes those versions kept, is rewritten once with its whole text, and `ktb check` warns `source-changed` for it until then.

[Epics](#epics) lists the marks a title can carry.

### Epics

Each `## Epic N:` section of an epics file becomes an intent that `depends_on` every `### Story N.M:` inside it.

- A story whose number names a story file (`1-2-…`, `story-1.2`, `1.2.story`) or a quick-flow `spec-N-M-…` is that file's intent. A file written later supersedes the section's record, or the live intent written by hand that stood for the story (see [After you update ktb](#after-you-update-ktb)), and keeps that intent's links and subject. When it is the story's one file, its checks keep the numbers that record gave them, and a check it did not have takes a number it never held. An intent written by hand for a story whose file already has a record is left as it is: retire it by hand. A letter or a third part after the number is part of it: `Story 1.2a` and `1-2a-…` are story 1.2a, and `Story 1.2.1` and `1-2-1-…` are story 1.2.1, never 1.2 or 1.21. A file named after the story, by its number and title slug or by its tracker key, is its file too, even when the name reads as a longer number (`Story 1.2: 3-step wizard` and `1-2-3-step-wizard.md`).
- Any other story becomes an intent from its section, tagged `story`, with the tracker's status for its number and title.
- Its checks come from its acceptance block, or from its own text before any sub-heading: one per `**Given**` block, else one per bullet with its sub-bullets joined on, else one per paragraph. Each names its line.
- A dropped story arrives as history, and its epic does not wait on it.
- The story's own mark wins over the tracker. A mark is one of these:
  - `not pursued` opening its title, also after a `KEY:`. In capitals it also counts after an arrow, or ending the title after a dash or colon;
  - a status word in capitals opening or ending the title (`DROPPED`);
  - words in capitals that say the work went elsewhere, opening the title or after an arrow (`MOVED to 4.1`, `HANDED TO 4.2`, `CHARTERED as 5.1`);
  - a bracket holding only a status (`(superseded by 9.5)`);
  - a `Status:`, `Resolution:` or `Resolved` line before its first sub-heading.

Story sections are not part of the epic's own text. A tracker key whose story is only a section counts as matched.

A story read from its own file still has its section in the epics file, and no record holds that text. So that an edit there is not lost without a word:

- When the story's file takes over the record its section, or an intent written by hand, gave it, the item's `changes.text_dropped` lists each line of the section that the file's own record does not hold, such as a moved `Depends on:` or an amendment. Of the old record only its checks count, as the reply lists those as kept or removed: a line only an intent you copied from the section held is listed too. Carry what still matters into a record by hand.
- Later, the story's `source` carries a digest of its section after its hash (`path#hash.digest`), and its epic's a digest of those, whatever order the stories are in. An edit to the section makes the story and its epic `changed`, with `changes.section` naming the section, and `ktb check` warns `source-changed` until the import. Records written before digests stay `same`, and show such an edit from their next rewrite.
- A story an intent written by hand stands for (see below) adds its section's digest to its epic's, after an `h`. The import never rewrites that intent, so an edit to the section makes the epic `changed`: update the intent by hand. An epic written before this part stays `same` until its next rewrite.

### Story folders

A file the tracker does not list is imported only if it reads like a story: it has a `Story` heading or acceptance criteria.

A story file is matched to its tracker key in this order:

1. by name;
2. by the longest key of its `N-M-` number that BMAD cut at 64 characters and that starts its name;
3. by the one key its name starts, as with a quick-flow `spec-N-M-…` named by a shorter slug;
4. if it reads like a story, by the one key with that number.

A key that another file beside it is named after is not taken.

The reply lists what needs a look:

| Field | Holds |
| --- | --- |
| `skipped` | files in story folders that are not stories, such as reviews and runbooks |
| `tracker` | how `sprint-status.yaml` matched the story files: keys without a file, and story files without a key |
| `stale` | live record IDs for a skipped file or a section its document no longer has. Import matches the full path relative to the repo, so a file with the same name elsewhere is unaffected. Supersede or drop these records by hand |
| `orphans` | dated status lines of a deferred-work ledger that come before any entry of their section, as `path:line: text`. Move each under its entry |
| `unlinked` | links the records would leave out, as `path@key rel:path@key`: the document linked to is neither imported now nor held by a live record, as with `--only`. A dry run lists the same |
| `tracker.merged` | each story the tracker has not marked done that a merge on `HEAD` names since the tracker was first committed, such as a squash merge `… (21-5) (#398)` or a merged branch `…/21-5-…`, and that no later revert took back. It gives the story's status and the commit |
| `tracker.conflicts` | each story or spec whose own status and tracker row name different states, such as a file still `ready-for-dev` that the tracker marks `done`: its `file`, its `file_status`, the `tracker`'s word and `kept: "file"`: the file's own status is the one imported. A document whose records hold a state set by hand that it does not give is listed too, with `kept: "hand"`, the `hand` state and the record `ids`. A state a ktb move wrote and the document has not changed since is listed with `kept: "ktb"` |
| `statuses` | what import did with `[[status]]`, in a repo that has them or on a first BMAD import (absent when it has nothing to say): `adopted` (each status taken from the tracker's legend: `name`, `description`, `done`, `active`, `next`), `written` (true once a real import wrote them to `ktesio.toml`), `unmatched` (each source word no status names: `word`, `count`, `files`), `left_out` (legend names the status model refuses), `needs_ktb` (the ktb version the written table needs) and `notes` (why adoption fell back, was refused or was skipped) |

Statuses still come from the tracker. When `tracker.merged` names a story, update the tracker, or restate the intent with `ktb record intent --supersedes ID --state done`.

When `tracker.conflicts` names a file, fix the stale word: the file's `Status:` line or front matter, or the tracker row. Or restate the intent with `ktb record intent --supersedes ID --state done`.

### A state set by hand

A state set by hand sticks. When the file can't be fixed, as when the documents are imported from an archive with `--source-ref`, restate the intent with `ktb record intent --supersedes ID --state S`. On an imported intent that writes the tag `state-by-hand`. Every later import keeps that state while the document still gives the state it gave before the restatement:

- A record left `same` is not rewritten.
- A record whose document text changed is rewritten with the document's other changes. It keeps the hand status tag, its `Status:` lines set to that state, and `state-by-hand`.
- `tracker.conflicts` lists the document with `kept: "hand"`. A terminal prints one `states set by hand kept` line. With no tracker, the record is in `state_drift` with `kept: "hand"`.

A restatement made before the tag counts too: one that kept the importer's `source`, hash and all, with another status. A story whose document gives no state keeps the hand state and is not listed. `ktb check` reads a kept state the same way, so it gives no `source-changed` for it.

When the document later gives a new state (another word in the file, or in the tracker row when the file has none), that new word wins. The record takes it and loses `state-by-hand`, since the document made a new statement. When the document comes to give the hand state, nothing is listed. To hand the state back to the file, restate the intent with the state the file gives; its next new word then wins. A story's own file that takes over its epics-section record imports the file's word: the section record's hand state does not move to the file. A file that only moved to another folder keeps its hand state.

## Statuses

Import reads a repo's statuses from `[[status]]` in `ktesio.toml`, and it can write them. See [Status rules](@/docs/statuses.md) for what each status does.

### A first BMAD import adopts BMAD's statuses

A first BMAD import into a repo with no `[[status]]` takes the story statuses from `sprint-status.yaml`: the `Story Status:` list in its `STATUS DEFINITIONS` comment, in the file's order. With no such list, it takes BMAD's documented five: `backlog`, `ready-for-dev`, `in-progress`, `review` and `done`. The flags go by name: `in-progress` is `active`, `review` is `next = false`, and `done` is `done`.

Adoption needs a tracker that lists at least one story key (`1-2-name`), a full import (not `--only`), and no record already imported from a document. The table is written to `ktesio.toml` before any record, so the tags on the records name statuses the table defines. The rest of the file is untouched.

**Older ktb refuses the table.** Once `[[status]]` is in `ktesio.toml`, a ktb older than the one that wrote it (a teammate's, CI, the MCP server) refuses the repo. The reply's `statuses.needs_ktb` names the version, and a terminal prints the warning, on a dry run as well. Pass `ktb import --no-statuses` to keep the built-in four and avoid it.

- The dry run lists the statuses it would adopt in `statuses.adopted` (`name`, `description`, `done`, `active`, `next`), and writes nothing.
- A real import sets `statuses.written` and lists them the same way.
- `ktb import --no-statuses` keeps the built-in four instead.
- A SpecKit import keeps the built-in four.

Guards, each reported in `statuses.left_out` or `statuses.notes`:

- A legend name the status model refuses (anything but `a-z`, `0-9` and single inner dashes, or a word that marks a dropped record) is left out and listed in `left_out`.
- The table is checked before it is written. If it would not load, nothing is written and the built-in four stay.
- A legend of more than 16 statuses is taken for noise: BMAD's documented five are used.
- A note says so when no adopted status is `done`, since nothing then marks a record finished.
- When adoption is skipped because of `--only`, or because records were already imported from documents, a note says why and the built-in four stay.

### A repo's own table is matched, not rewritten

When `ktesio.toml` already has `[[status]]`, import matches the source words against it and leaves the table as it is. A source word matches a status by its name, then by its aliases. The match ignores case, reads `_` and spaces as `-`, and uses the word's leading words, so `Ready for Dev - see #12` matches `ready-for-dev`. The longest opening that matches wins. Leading symbols (`>`, `*`, an emoji) and closing marks (`` ` ``, `*`, quotes, `_`) are stripped first.

An opening counts only when nothing follows it or a separator does: ` - `, a dash (`—`, `–`), `(`, `:`, `,`, `;`, `)`, `]`, `#`, or a closing `.`. So `Done pending QA`, `Done?` and `done-ish` are not `done`.

A word that matches no name or alias gives the record no status tag. The record is still written. Each such word is listed in `statuses.unmatched` with its count and the files that held it. `word` is the value's opening (up to six words, to the first mark other than a space, `-` or `_`), lowercased and joined with `-` (`Ready for QA (soon)` is `ready-for-qa`); a value of symbols only is counted by its first 40 characters. Fix the table or the document, then import again. With nothing unmatched, `unmatched` is left out.

A deferred-work entry's own state (open, in progress, done) is not matched by word. It takes the first status of that kind: the first with `done = true`, the first `active` one, or the first with no flags that is not held (`next` true). With no fitting status it gets no tag, and it is never listed as unmatched. A dropped entry stays history.

A repo with `[[status]]` needs this ktb version or a newer one. An older ktb refuses the table (see [Versions](@/docs/statuses.md#versions)).

### A re-import keeps a state ktb or a person set

A re-import keeps a state that a ktb move wrote (`kept: "ktb"`) and a state set by hand (`kept: "hand"`), for as long as the document's word is unchanged. A changed word in the document wins. Both kinds are reported with their `kept` value, in `tracker.conflicts` or, with no tracker, in `state_drift`. A terminal prints `states moved by ktb kept` for a conflict and `state moved by ktb kept` for a drift entry (`states set by hand kept` and `state set by hand kept` for the other kind). A kept ktb move keeps its `moved-by-ktb` tag and its `Moved:` line. The rules for hand states are in [A state set by hand](#a-state-set-by-hand).

## An old checkout

`ktb import` reads the checkout as it is, so an old one imports old documents. When `HEAD` is behind its upstream branch, as the last fetch left it (nothing is fetched):

- `ktb init` and `ktb import --dry-run` name it in `behind` (`commits`, `upstream`) and print a warning;
- `ktb import` stops with exit 3 before it writes anything. Pull first, or pass `--force` to import the checkout as it is.

A branch with commits of its own on top (`ahead`) gets the warning only.

## An older ktb

An older `ktb` may import otherwise than the dry run a newer one showed. When `.ktesio/installed` names a newer `ktb` than the one running:

- `ktb import --dry-run`, and an import with `--force`, name that version in `newer` and print a warning;
- `ktb import` stops with exit 3 before it writes anything. Run `ktb update` or move the mise pin first, or pass `--force`.

An import by the same `ktb` writes what its dry run reported.

## Preview an import

`ktb import --dry-run` reads everything and writes nothing. The reply has the same fields as a real import, so you can check `counts`, `by_type`, `folders`, `skipped` and `stale` first.

For each `changed` item, the dry run and the import give `changes`: what differs from the record the item supersedes.

| Field | Holds |
| --- | --- |
| `links_added`, `links_removed` | `depends_on` ids, or `path@key` for a record not written yet |
| `relinked` | linked records that are rewritten too |
| `revives` | `history` records the rewrite ends, because the document is live again |
| `retires` | part intents the rewrite supersedes, because the document no longer has them and no other record depends on them, and other live records at its place |
| `moved` | the old `path@key` |
| `checks_added`, `checks_removed` | checks, read without `acN:` and `(line N)`; a document whose checks move into or out of parts is compared whole |
| `tags_added`, `tags_removed` | tags |
| `title` | set when the title differs |
| `body` | set when the text outside the checks differs |
| `lines` | set when only line numbers moved |
| `numbers` | set when only `acN` numbers moved, as when an older import numbered each part from `ac1` |
| `section` | the epics-file section, `path@heading`, whose text changed under a story read from its own file |
| `text_dropped` | when a story's file takes over its record, the section's lines its own record does not hold, other than the old record's checks; not cut at five |

Each list holds five at most, and `more` counts the rest per list. The text output gives the changes in one line under the item, or `source hash only` when nothing else differs, then one `drops check:` line for each check the rewrite no longer has and one `drops epics text:` line for each line in `text_dropped`.

## Re-import and sources

Each record keeps its `source`: the file, the section and a content hash. A re-import skips what it already has and supersedes what changed. So you can keep editing the documents and run `ktb import` again.

One import settles what its dry run reports: a dry run after it is all `same`. Two branches that each re-imported a document leave two live records at its place; the record that reads as the document does now, else one whose state was set by hand, else the newest, stands for it, and the next rewrite there supersedes the others too (`retires`), so a document that reads the same is rewritten once. `ktb check` reports the place until then. Records are written after those they link to, and a link names the live record at its place, following `supersedes`, as when a hand restatement replaced the imported one.

A record that import would write exactly as the live one reads (kind, title, body, tags and links) is `same`, even when the hash in `source` differs. Nothing is written for it. A `(line N)` that moved is no difference either: the record keeps the lines it was written with until something else in it changes. The reply's `lines_moved` names each document whose lines moved under records it kept, because text no record holds, such as a dated note, was added or removed there. It names the document on every import until a change to those records rewrites them with their new lines. The reply's `state_drift` names each record left `same` whose status tag is not the one its document gives (`id`, `source`, `record`, `document`), as when a restatement kept the importer's `source` and hash. Nothing is rewritten for it: restate the record, or fix the document. A state set by hand that the import keeps is not drift: it is listed in `tracker.conflicts`, or here with `kept: "hand"` when no tracker was read. A kept ktb move is listed the same way with `kept: "ktb"`. See [A state set by hand](#a-state-set-by-hand). An intent holds its document's summary and checks, and its `Full text:` names the rest.

- **Pinned to a commit:** a record's `Full text:` or `Source:` line names its document `at <commit>` (12 hex digits) when that commit's file holds the text the import read, so `git show <commit>:./<path>`, run where `ktesio.toml` is, prints it after the document is deleted or its branch is merged. The commit is the first `--source-ref` that holds it, else `HEAD`. Only the lines naming the record's own document are pinned: a `Source:` line in the document's text stays as written. A document no such commit holds (not committed, edited since, or outside git) is named by path alone, and the reply's `unpinned` lists it: commit it, or pass the commit it came from, before the import that writes it. Keep that commit reachable: a squash merge drops a branch's commits. The pin is no part of the hash, so a re-import over records written before rewrites none, and a record keeps its pin, or its plain path, until its document changes.

- **Symlinks:** the path in `source` is the file's real path in the repo. A document read through a symlink (a `_bmad-output` link to `docs/_bmad`, say) is recorded where git holds it, and the reply's `links` names each symlink as `name -> real path`. A link that leads out of the repo has no such path. Its records keep the link's name, and `links` says `(outside the repo)`.
- **Parent folders:** if an older `source` contains `..`, import follows any symlink before stepping up a folder. It skips that path if a folder is missing or the path leaves the repo. A missing file can still count as a move when its folder resolves inside the repo.
- **Moved files:** a file that moved, through a renamed output folder or a removed symlink, supersedes its old record too. A match on the file name alone also needs the same title, or another whole document that moved between the same two folders: when a SpecKit feature folder is renumbered, its plan follows its spec. If that old record was already superseded, the document stays settled under its new path and is not imported again.
- **Records you replaced:** a record that supersedes an imported one keeps its `source`, so the next import reads it as that document's record. See [Superseding](@/docs/records.md#superseding).

Between imports, a record keeps the text it was imported with. `ktb check` reads the documents again and compares them as an import would, writing nothing, and warns `source-changed` for each one whose records no longer match it. A hash alone is no difference. The finding names the records and the `ktb import --from ...` that supersedes them. When git shows the document as it was in the commit that added the records, the finding says the document is unchanged and that this ktb reads it differently, as after an upgrade. When the document differs from that commit, it says the document changed. Records not yet committed, or a shallow clone, leave git without an answer, and the finding says neither. It is one finding per document, in both scopes, and a document or section that no longer exists gives none. `ktb digest` lists it with its other drift lines.

## Clean up the old framework

Cleanup is optional. `ktb import --cleanup` removes only three things:

- the framework's scaffolding: its agents, commands and templates. For BMAD that is, under `_bmad/`, the `_config/` folder, BMAD's config files and the folders whose files its install manifest lists. With no manifest, it is only BMAD's module folders;
- the framework's entries in host folders (`bmad*`, or SpecKit's `speckit*`), `.opencode/commands/` included;
- the framework's own block in `AGENTS.md` or `CLAUDE.md`.

It never removes specs or docs. `_bmad/custom/` stays too, unless it holds only BMAD's commented template. Everything it leaves is reported as `kept`.

Preview it first:

```sh
ktb import --cleanup --dry-run
```

The dry run and the cleanup itself list `references`: tracked files outside the scaffolding that still mention a path it removes, such as a `package.json` script or a CI step. Real uses come first, and code and config before Markdown. `comments` names the files that mention such a path only on comment lines, such as a `#` note in `.gitignore`. An ignore rule, a shebang or an `#include` is a real use. Fix or drop the real uses before you clean up.

## The rules block while the old framework is there

BMAD and SpecKit each keep a workflow block in `AGENTS.md` or `CLAUDE.md`: `<!-- bmad:context -->` or `<!-- SPECKIT START -->`. While that block is there, the old framework stays in charge:

- `ktb init` writes a Ktesio Build block that defers to it. Where the two disagree, the old block wins.
- The MCP instructions say the same.
- `ktb doctor` shows a `rules conflict` row.
- The `status`, `pack` and `recall` tools work alongside it.

`ktb import --cleanup` removes the old block and rewrites the Ktesio Build block with the normal rules. The reply's `rules_block` names the files.

A rule file with a block that is a link out of the repo stops the cleanup (exit 3) before anything is removed. A block with no end marker is left alone and named in `rules_open`. Delete it by hand, then run `ktb init`.

A session that started under the old block is told in its next tool reply, and in every `status` after it, since a host reads the instructions only once. Restart the session to load the new rules.

`ktb init` hints at a BMAD or SpecKit layout only until it is imported. Afterwards, `ktb verify` fails a task that removed the Ktesio Build block from `AGENTS.md`.

## After you update ktb

A newer import may read what an older one left out. In a repo migrated earlier, preview first:

```sh
ktb import --from bmad --dry-run
```

It may also read fewer checks: a story file's notes and tasks are no longer checks, and a split document's parts are numbered as one list. The dry run lists those rewrites with `checks_removed`, `retires` or `numbers`.

An `epics.md` story with no file of its own is not imported when one live intent you wrote by hand (one with no `source`) already stands for it. The reply lists it in `matched` (`story`, `id`), its epic depends on that intent, and the intent is left as it is until the story gets a file of its own, whose intent then supersedes it.

A hand-written intent stands for story `N.M` in one of two ways:

- its title opens with that number (`N.M:`, `Story N.M`, or `KEY-N.M:` with an upper-case key) and shares a word with the story's title. `N.M1`, `N.Ma` and `N.M.1` are other numbers, so `KEY-1.2a:` stands for story 1.2a, never 1.2;
- its `ref` names the story: `path#Story N.M`, `KEY-N.M` or the tracker key.

A title or `ref` that names another number, or a `ref` to another file, rules the intent out. Unless the `ref` names the epics file, no other epics file may write the same number. A story with two such intents is imported as before.

Copies an earlier import made stay that import's records. Retire them with one decision tagged `history` that supersedes each, and the next import moves each epic onto the hand-written intent.

A PRD's part (a requirement's section, see above) is left the same way to live hand-written intents whose `ref` names the PRD: those whose title, after the PRD's title, opens with the requirement id the part's heading opens with (`FR-12`), or, for a heading with no id that names NFRs, non-functional requirements or success measures, those whose title names the same and holds no requirement id. The reply lists each in `matched` as `path@heading`, and the PRD's intent depends on them. A part an earlier import wrote stays its record: to drop such copies, retire them with one decision tagged `history` that supersedes each, and the next import leaves their parts to the hand-written intents.

A PRD whose own record a hand-written intent superseded stays settled under it. Parts no intent stands for are still imported, and that hand-written intent, unless dropped, is restated to depend on them, keeping its title, body, tags, `ref`, `subject` and links. The dry run lists the restatement as `changed`, with no `source`.

A deferred-work entry is left to a hand-written intent the same way. The intent stands for the entry when its `ref` or body names the ledger file and its title or body holds the entry's bold lead or first line, of at least four words. The reply lists the entry in `matched` as `path@key`. With two such intents for one entry, or one intent for two entries, the entry is imported as before.

Imports before 0.0.5 kept only the first 20 checks of a long intent and ended them with `(N more in <path>)`. `ktb check` warns `cut-checks` for each live intent that still has that line, in both scopes, and names the document. Import the document again and every check comes back, in part intents when they don't fit one record.

## Import some documents only

`ktb import --only PATH` imports only the documents under that file or folder. Repeat `--only` for more paths. Both the preview and the import limit `skipped` and `stale` to those paths. It exits 2 for a path with no document, or with `--cleanup`.

When an imported document links to one you left out, and that one has no record yet, the link is missing. The next full import writes the record again with it.

## The ktb-migrate skill

The `ktb-migrate` skill runs these steps for you in the agent, and asks before anything that needs a person:

1. It previews with `ktb import --dry-run`. If the repo has both frameworks, it asks which one is live.
2. It runs the import and summarises the counts.
3. It runs `ktb check` and resolves the findings.
4. It spot-checks the two most important intents with `ktb recall <id> --full`.
5. It offers the cleanup, shows you `references`, and runs it only with your yes.
6. If `ktb doctor` still shows `rules conflict`, it removes the old block with your yes and runs `ktb init`.

It ends with the next step: `/ktb-build <intent id>`.
