---
title: "Records"
description: "The .ktesio/ file format: every record kind, field, link and tag, and the drift that ktb check reports."
weight: 20
extra:
  group: "concepts"
---

Records are the project memory: what to build, what was decided and why, and what was assumed. This page is the reference for their format. Read it when you write or review a record by hand, or when `ktb check` reports one.

Each record is one file under `.ktesio/`: Markdown with TOML front matter. Records are reviewed in PRs like code. Here is a shortened example from this repo.

```text
.ktesio/decisions/dec-azbncm.md
+++
id = "dec-azbncm"
kind = "decision"
title = "Hand-rolled synchronous MCP server with one worker thread for verify and sync"
created = "2026-12-16"
links = ["implements:int-6215cs", "implements:int-r8rhdc"]
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/signal.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["mcp", "verify"]
+++

The server runs verify and sync on one worker thread so reads can continue.
```

## Kinds

| Kind | Id prefix | Folder | What it holds |
| --- | --- | --- | --- |
| intent | `int` | `intents/` | what to build, with `acN:` acceptance checks |
| decision | `dec` | `decisions/` | a choice and why it was made |
| contract | `con` | `contracts/` | an interface others rely on |
| assumption | `asm` | `assumptions/` | a call made without asking. It needs `confidence` and `leash` |
| question | `qst` | `questions/` | a call waiting for a person |
| lesson | `les` | `lessons/` | what to do differently next time |
| control | `ctl` | `controls/` | a rule `verify` enforces, with `check` and `severity` |

Ids are random, so records made on different branches never collide. A record is never edited once something depends on it. A new record `supersedes` it, and "superseded" is derived from that link. Recording a record with the same kind and title as an active one returns the existing id instead of a duplicate.

## Fields

| Field | Required | Rule |
| --- | --- | --- |
| `id` | yes | `<prefix>-` and 6 characters from `0-9a-z` without `i`, `l`, `o`, `u`. It must match the kind and the file name. `record` assigns it. |
| `kind` | yes | One of the kinds above. It must match the folder. |
| `title` | yes | One line, 1 to 120 bytes. `record` refuses a longer title, or one of more lines, with a usage error that names the limit, and writes nothing. Import cuts a longer document heading at a word, ends it with `...` and opens the body with the rest. |
| `created` | no | Date the record was written, `YYYY-MM-DD`. `record` sets it to today. |
| `links` | no | Edges to other records as `rel:id`. See [Links](#links). Each target must exist. |
| `supersedes` | no | Ids of the records this one replaces. Each must exist and must not be this record. `record` fills `source`, `ref` and `paths` from them when it is not given one: see [Superseding](#superseding). |
| `paths` | no | Files, folder prefixes or `*` globs, relative to the repo, `/` separators, no `..`. Packs for tasks that touch them include the record, and `check` flags it when they change. |
| `tags` | no | Lowercase letters, digits and `-`. Risk tags change routing, the guard and review (see below). |
| `subject` | no | A short key for what a decision or contract settles. Two active ones must not share a subject, unless one `depends_on` the other: it extends it. A call whose subject matches an active decision is settled by it. |
| `ref` | no | A tracker reference, such as `LIN-123`, `#45` or `AB#678`, or a Markdown or text file in the repo that the record restates, such as `docs/prd.md` or, for one section, `docs/prd.md@FR-56: Refunds`. `check` warns `ref-changed` when that file changes after the record. Verify adds it to commits as a trailer when `[trackers] trailers = true`. See [Commit trailers](@/docs/verification.md#commit-trailers). |
| `source` | no | Where an imported record came from, as `path[@key[~n]]#hash`: the file, the section key when one file gives several records, and a content hash. Import uses it to skip unchanged files and supersede changed ones. `record` takes it from `--source` or, on a superseding record, from the records it replaces: see [Superseding](#superseding). |
| `check` | controls only | The command `verify` runs to enforce the control. |
| `severity` | controls only | `error` fails verify; `warn` only reports. |
| `confidence` | assumptions only | 0 to 1. Required on assumptions. |
| `leash` | assumptions only | The number of tasks that may build on the assumption before it is accepted or rejected. At least 1. Required on assumptions. |

Any other key is an error, unless a newer `ktb` set the repo up: see [Records a newer ktb wrote](#records-a-newer-ktb-wrote). The body is Markdown, at most 8 KB. Split a longer record: move a part that stands alone into a record of its own (with the same `paths`, and its own `subject` or none) and link to it with `depends_on`. A pack for the files both cover finds both; a pack of the first record by id brings the part, and `recall --from ID --edge depends_on` lists it. An intent does the same with parts, as a goal does. A record that supersedes another needs only what is true now: the superseded records keep the history, and `recall --from ID --edge supersedes` walks it.

`ktb doctor` counts invalid files and `ktb check` reports each one as an `invalid` error. Every other command skips them. See [Drift](#drift).

### Records a newer ktb wrote

A newer `ktb` may write a key, a kind or a link relation this one does not have. When `.ktesio/installed` names a newer `ktb`, such a record is read without the part this one does not know (`dec-htxs5c`):

- Its `supersedes` and links count, and search, packs and `recall` show it. A record of a new kind, in a folder of its own, has the kind `unknown`.
- `ktb check` warns with one `newer-ktb` finding that names the records and what is not known. What this `ktb` does know must still follow the rules on this page. A link to a record of a kind this `ktb` does not have is not a `broken-link`.
- A control's `check` runs as if the unknown key were not there, and `verify` says so in `flags`, and in the failure when the check fails: a newer `ktb` may judge it otherwise.
- This `ktb` never writes one anew, as the part it does not know would be lost. `record --state`, `--map-status`, `accept`, an import and a record of the same kind that supersedes it exit 3 and write nothing. Status moves leave it where it is: the reply of `plan`, `verify`, `sync` or `record --state` names the move, each later `sync` names it again, and the first `sync` of an updated `ktb` makes it. `record --supersedes ID --fresh` still replaces it, taking nothing from it.

Without that stamp such a record is `invalid`, as a typo is, and the error adds that a newer `ktb` may have written it.

### Superseding

When you replace a record, write the current rule in terms someone would use to find it. Say what changed and keep exceptions next to the rule. For example, “Guest checkout is disabled because every buyer must sign in before ordering” answers an old question without repeating the old permission. If the rule splits, put each condition with the decision that now owns it.

Check the replacement with `ktb recall --text "is guest checkout still allowed"` and with the new technical term. Read the result to make sure it answers both questions. A high rank alone cannot tell you whether the advice is current.

To try this on sample records, run `python3 scripts/recall_rewrite.py target/release/ktb` with the default model cached. It compares two temporary copies of the v0.0.38 records with identical replacements except for one explanatory sentence each. Use `--model off` for text search alone.

A record written with `supersedes` keeps what ties the old one to the repo. For each of `source`, `ref` and `paths` that the call does not set, `record` takes the value from the superseded records of the same kind:

- `paths` are merged, in the order the records are named.
- `source` and `ref` carry when those records hold one value between them. Two different sources leave the field empty.
- `source` goes to one live record only: a second record that supersedes the same one (a split) is written without it.
- A record of another kind is not read: a decision that supersedes an intent does not take the intent's source.

`--fresh` (`fresh: true` in a tool call) writes only what was given. It only matters with `supersedes`. Title, body, tags, links and subject are never copied.

The reply's `inherited` lists what was taken, as `{"ref": "LIN-7", "paths": ["src/a.rs"]}`, and a terminal prints it on one line. It is left out when nothing was taken. If the new record is about something else, write it with `--ref ""` (`"ref": ""`): it then has no `ref`, and `source` and `paths` still carry. A `ref` left out (or `null`) carries.

So the record that replaces an imported one is still found by its `source`, and the next `ktb import` reads it as that document's record: unchanged while the file is, superseded when the file changes.

A decision that supersedes decisions also gets `built_on` in its reply, a list to read before deciding what the new choice must revisit. Each entry names an old decision. `commits` lists commits that touch the decision's paths and cite it. `path_only` counts commits that touch those paths without citing it. The list starts at HEAD, newest first. Each commit has `sha`, `subject` and `task` (the commit's `Ktesio-Task` when it is a task id, or empty). `more` counts the remaining citing commits. `path_only_newest` shows up to three of the newest commits counted in `path_only`. `tasks` lists unfinished tasks in this checkout's run state whose files fall under those paths. `tasks_more` counts the rest. Shape: `built_on: [{"id": "dec-old", "commits": [{"sha", "subject", "task"}], "more": N, "path_only": N, "path_only_newest": [{"sha", "subject", "task"}], "tasks": ["tsk-…"], "tasks_more": N, "note": "…"}]`; `more`, `path_only`, `path_only_newest`, `tasks_more` and `note` appear only when there is something to say.

A commit cites the old decision when it changes a record that cites it (a link or `supersedes` to it, or its id in the body), or when its message names the decision, an intent the decision links to, or an intent that cites it or sits on those intents' `supersedes` chains (older or newer), as a whole word (`dec-abc1234` does not name `dec-abc123`). A big shared file is touched by most commits, so only the count of the others is given. To list them all, run `git log <sha>..HEAD -- <paths>`, with the commit that added the old decision's file (`git log --diff-filter=A -n1 -- .ktesio/decisions/<id>.md`) and its `paths`.

The list is bounded: at most 50 commits over the whole reply (a later decision gets `more` for what was cut), subjects clipped to 100 characters with control and Unicode format characters removed, and at most 50 tasks per decision. Paths are read as in `plan`, relative to the folder with `ktesio.toml`, with `./` and a trailing `/` trimmed. The commits start after the one that added the old decision's file; a decision not committed yet lists commits whose committer date is on or after its `created`. A shallow clone's grafted root is left out. `note` says why a list may be short: git failed or is missing, or the run state exists but cannot be read (a missing one says nothing). Tasks are matched by their files, since the run state does not keep which decision settled a call. It is read-only and reverts nothing, and a decision with no `paths` gets empty lists.

### Links

| Rel | Use it when this record |
| --- | --- |
| `implements` | carries out the target, such as a decision or contract that delivers an intent |
| `depends_on` | rests on the target, so the target changing may make this record wrong. `plan` links each assumption to its intent this way |
| `touches` | changes what the target covers without resting on it, such as a decision that alters a contract |
| `verified_by` | is proven by the target, such as a control or an intent whose acceptance checks test it |

Ktesio Build treats all four as edges in one graph: packs pull in linked records, `recall --from ID --edge REL` walks them, and `check` reports a link to a missing record as `broken-link`. `supersedes` is walked as an edge too.

A link names a record as it was when the link was written. When that record is superseded later (restated, rewritten, re-imported), packs, walks and `import` follow the link along the `supersedes` chain to the live record at its end, so the link is not rewritten. `status` does the same for a goal's parts, among intents only: a part superseded by a decision is not waited on. Of two records that supersede the same one, the newer is followed. `check` does not follow a link between decisions on one `subject`: one that rests on a superseded decision is reported against its successor, since what it rests on changed. `recall` lists such links in `followed`, as `depends_on:int-old -> int-new`.

### Risk tags

Risk tags change routing, the guard and review:

| Tags | Keep a task on balanced or deep | Mark a call as hard to undo | Add the security lens to review |
| --- | --- | --- | --- |
| `security`, `auth`, `money`, `payment`, `migration`, `public-api`, `schema` | yes | yes | yes |
| `data` | yes | yes | no |
| `dependency`, `contract` | no | yes | no |

A record's tags reach every task whose files its `paths` cover, except the floor of a task the plan calls `docs` or `chore`: see [Routing](@/docs/routing.md#risk-tags-set-a-floor).

When a call is hard to undo, the guard asks sooner, and an assumption it does make gets a short leash. See [Routing](@/docs/routing.md#risk-tags-set-a-floor), [the guard](@/docs/planning.md#the-guard-the-cost-of-being-wrong) and [Review lenses](@/docs/verification.md#review-lenses).

Two more tags are read: `copy` on a call means the guard always asks, and `hot` on a task adds the performance lens.

### Status tags

An intent's `status-<name>` tag names one of the repo's statuses: the built-in `open`, `in-progress` (doing), `on-hold` (held: never built next) and `done`, or the ones `[[status]]` in `ktesio.toml` defines. `status` reads a tag through its status's flags, and doesn't read a tag that names no status. See [Status rules](@/docs/statuses.md). `ktb import` writes the tags from the source tracker, along with `status-dropped`. `ktb record intent --supersedes ID --state S` restates an intent with another one, keeping its body with the body's own `Status:` lines set to match. On an imported intent (one with a `source`) it also writes the tag `state-by-hand`, and a re-import keeps that state until the document gives a new one ([A state set by hand](@/docs/migrate.md#a-state-set-by-hand)). See [Intent states](@/docs/status.md#intent-states).

### Body

When you submit a new body through `ktb record` or MCP, CRLF line endings become LF. The check ignores whitespace trimmed from the start and end of the body. In the remaining text, it rejects trailing spaces, tabs, carriage returns and a space before a tab in indentation. Imports and status copies keep their existing behavior. The error names the first affected line in your input, counting from 1. Correct that line and resubmit the body. This applies inside code blocks too. Use a backslash at the end of a Markdown line for a hard break. The check never edits existing records.

The first non-empty line is the summary `recall` shows, cut to 120 bytes. Make it state the point: the choice for a decision, the call for an assumption, the rule for a lesson. Then say why, and what would make you revisit it.

Intent bodies list acceptance checks as `ac1: ...`, `ac2: ...`. A test cites a check as `<intent-id>#ac1` in its name or a comment. With `require_ac_tests`, verify fails a task whose checks no test cites, unless it is a `docs` or `chore` task: its commit's `Ktesio-Checks:` trailer cites them. `plan` takes checks as `ac1` or `<intent-id>#ac1` of the plan's own intent (or one it superseded), and refuses ones the intent doesn't list and ones that name another intent.

A test can keep citing the original ID through any number of status changes. For example, after a move to review and back to in-progress, the task pack shows the latest ID, and `status`, `check` and `verify` still accept the original citation. A change to the body beyond its status starts a new history for citations and leaves the old slice on its original intent. Restoring the old wording later does not restore its evidence.

When two intents replace the same one, only the newer successor (by `created`, then ID) can inherit the old citation. Ktesio Build checks each step on that branch, even if the branches later merge. A chain that loops has no live end to inherit citations.

A **goal** is an intent with `depends_on` links to other intents, its parts. The links are in build order. `ktb-shape` writes one for a broad ask such as "prepare the release", and `status` reports its progress. See [What's left and what's next](@/docs/status.md#what-s-left-and-what-s-next).

## Drift

Records go out of date as the code moves. `ktb check` compares them with the repo and reports each mismatch as a finding: a `kind`, a `severity`, the record's `id` and a message. An `error` fails the check. A `warn` is for a person to look at.

| Kind | Severity | What it means | What to do |
| --- | --- | --- | --- |
| `invalid` | error | a record file breaks a rule on this page | repair its front matter as the message says |
| `newer-ktb` | warn | records hold a key, a kind or a link this `ktb` does not know, and `.ktesio/installed` names a newer one ([above](#records-a-newer-ktb-wrote)) | run `ktb update`, or move the mise pin. If the newer `ktb` calls it `invalid`, it is a typo |
| `broken-link` | error | a link or a `supersedes` entry names a record that does not exist | supersede the record without the dead link, or restore the missing record |
| `contradiction` | error | two or more active decisions or contracts share a `subject`, and none `depends_on` the other | supersede the older ones |
| `forked-chain` | warn | two or more records supersede one record, and their chains end in more than one live record, two of them of one kind with the same title or from the same source document, as when two branches each restated it. A split, whose parts have their own titles, is not one. A link to it reads as one of them only. The message names every live end, the one a link reads as, and the records whose links name it | write one record that supersedes every live end, with the message's `ktb record` line and its body on stdin. An intent whose body is one end's word for word keeps that end's test citations |
| `dropped` | warn | an active record carries a status tag that says its source marked it superseded, rejected or dropped, or an active intent's title marks it given up (`Story 8.4: Points — SUPERSEDED`, `Deferred: HANDED TO 12.6`) | supersede it with what replaced it, or run `ktb import` again |
| `source-changed` | warn | an imported record no longer matches the document it came from: the document changed, or this ktb reads it differently. When git can tell, the message says which | run the `ktb import --from ...` the message names, with `--dry-run` first |
| `cut-checks` | warn | an import before 0.0.5 cut a live intent at 20 checks and left a `(N more in <path>)` line | import the document the message names again |
| `leash` | warn | an assumption has used its leash | accept or reject it |
| `gone` | warn | an entry in a record's `paths` matches no file. A file whose name differs only in upper and lower case is another file, on macOS and Windows too | supersede the record with the new paths |
| `stale` | warn | code under a decision, contract, control or assumption changed after the record was written. A record with no `paths` never gets it | read the record and the diff. If it still holds, confirm that id. Otherwise supersede it |
| `ref-changed` | warn | the repo file a record names in `ref`, or its section, changed after the commit that added the record | read the record and the document. Still true: leave it. Not true: supersede it |
| `stale-citation` | warn | a file outside `.ktesio/` cites a superseded record id; the message names each id, its first line and the live record at the end of its `supersedes` chain | cite the live ids, or list the file in `[check] keep_citations` |
| `status-undefined` | warn | in a repo with `[[status]]`: live intents carry a `status-<word>` tag that names no status (one finding per word) | map it: `ktb record intent --map-status WORD=NEW`, after a dry run |
| `status-behind` | warn | in a repo with `[[status]]`: a built intent sits in a status with no flags | restate it with `--state` to where it stands |

An intent that is done gets no `dropped` finding, whatever its title or tag says.

A record is never edited to fix a finding. Write a new one with `supersedes`.

Before reporting a glob as `gone`, `ktb check` looks for a match in the code index, then among tracked files still on disk in a Git checkout. For example, `docs/*.md` matches `docs/start.md` and `docs/**/*.md` also matches `docs/en/start.md`. If a symlink replaces `docs/`, files at its target do not count as tracked matches. Empty folders, deleted files and untracked assets outside the index do not count. If Git cannot list tracked files, the check exits with code 3. A literal path can still name an untracked file or a folder.

A link to a superseded record is no finding: readers follow it to the live record at the end of the chain. To have the file name the live id, supersede the linking intent with its body word for word and the new link. Its test citations still count, as they do for a restatement.

In a terminal, `ktb check` groups `stale` warnings that share the same first changed file in path order. Each id appears in full. `(+2)` after an id means two more files changed under that record. The summary counts each finding. Add `--json` to the same command for the individual messages and confirmation commands.

Review each record separately. If it still holds, `ktb check --confirm <id> [--note T]` writes `.ktesio/confirmed/<id>.toml` with the git blob id of each file that changed under that record since it was written. Commit it with the change. `check` then leaves those files out for that id until they change again. Run the command to confirm a record. The `check` tool call cannot confirm it.

`gone` and `stale` depend on the scope. By default, `ktb check` looks at records whose `paths` cover files changed since `HEAD`. A record written or changed alongside that code counts as current. With `--all`, it checks every record against the commits made after its `created` date. Both dates use UTC, so changing the committer’s time zone cannot move a change into another day. Questions are left out of both. A record file new since the record (not yet committed, added in the same commit, or in a commit the record's own commit does not reach, such as a later one or one merged from a branch) is not a change to it, so a record whose `paths` cover a records folder is not stale for it, nor does it lose its confirmation; an edit or deletion of a record that was already there counts.

`ref-changed` compares the file a `ref` names with its text in the commit that added the record: the section after `@` in the `ref`, else the one heading that reads as the record's title, else the whole file. A heading after `@` that the file did not have then gives no finding. Headings in code blocks do not count, and a symlink is not followed. One finding per file names its records. By default it looks at files changed since `HEAD`, with `--all` at every file a record names. Imported records (they have `source-changed`), done intents, `history` records and records not yet committed are left out.

`stale-citation` reads each file once, looking for ids such as `int-xxxxxx` or `dec-xxxxxx` with no letter, digit, `_` or `-` either side, and gives one finding per file. By default it reads the files changed since `HEAD`, and every tracked file for the ids whose live record is changed since `HEAD`, so a re-import or a restatement not yet committed names the files to update; once it is committed, run `ktb check --all`. With `--all`, it reads every tracked file. An intent restated only in status (`ktb record intent --supersedes ID --state S`, or a move) keeps its body and checks, so a citation of its old id still holds and is not reported; a restatement with another body is. Some files keep the ids they were written with and are left out: `.ktesio/`, a document any record, live or superseded, was imported from (its `source`) or names in `ref` (editing it would make that record `source-changed` or `ref-changed`), a dated file (an ISO date such as `2026-11-20` in its path, or a `date` key in its front matter), a changelog (`CHANGELOG`, `CHANGES`, `HISTORY`, `NEWS`, `RELEASES`, `RELEASE-NOTES`), the paths in `[check] keep_citations`, and symlinks, binary files and files over `[index] max_file_kb`.

`ktb digest` lists the same findings in its drift tables, except `leash`, which it shows with the assumptions to settle. [Check for drift](@/docs/status.md#check-for-drift) covers the command, and the `ktb-check` skill works through the findings with you.

### Review shared changes

If a ledger edit makes many decisions stale, run `ktb check --all --review`. Read the change and each decision. The command shows the complete changed paths and their Git blob IDs once per group, followed by each decision ID and title. A deletion has an empty blob ID in JSON. A decision with an additional changed path goes in a different group.

Select only decisions that still hold. Use the digest printed for that group, for example

```sh
ktb check --confirm dec-a1b2c3 --confirm dec-d4e5f6 \
  --expect "$digest" --note "Only the index entry changed"
```

The digest binds the reviewed versions of the files, decisions and group membership. If any change, review again. Duplicate IDs, a missing note or a selection across groups fail before any confirmation is written. A linked confirmation file or a file naming another ID cannot be used for a batch. Each selected decision keeps its own file under `.ktesio/confirmed/`. Commit those files with the change. Unselected decisions stay stale and another edit brings the warning back. To confirm just one reviewed decision, pass one ID with the digest and note.

## Generated files

- Git ignores `.ktesio/cache/`. Each `records-<kind>` file caches parsed records. Ktesio Build checks each entry against file metadata and refreshes the cache after edits, upgrades or changes to `.ktesio/installed`. Keep the directory. `ktb sync --full` can rebuild the index, but it cannot recover deleted [run state](@/docs/search.md).
- `.ktesio/learned/<member>.toml` holds routing outcomes shared with teammates. It is committed. See [Teams](@/docs/routing.md#teams).
- Every file is written whole, through a temp file and one rename. `ktb` writes none through a link that leads out of the repo: `record`, `share`, `check --confirm` and `import` exit 3 and name the link. `.ktesio` itself, or a folder in it other than `cache/`, may be a link to elsewhere in the repo.
