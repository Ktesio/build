---
title: "Records"
description: "The .ktesio/ format and every record kind."
weight: 20
---

Each record is one file: Markdown with TOML front matter. Records are reviewed in PRs like code.

```
.ktesio/decisions/dec-06c2yb.md
+++
id = "dec-06c2yb"
kind = "decision"
title = "Hand-rolled synchronous MCP server, not rmcp"
created = "2026-11-26"
links = ["depends_on:int-4k2m9p"]   # rel: implements | depends_on | touches | verified_by
supersedes = ["asm-7q1x0d"]         # replaced records; they are never edited
paths = ["crates/ktesio-mcp/**"]    # code it applies to
subject = "mcp-server"              # one active decision per subject
+++

Body in Markdown.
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
| `title` | yes | One line, 1 to 120 bytes. `record` cuts a longer title at a word and ends it with `...`; the rest opens the body, and `moved` in the reply counts those bytes. |
| `created` | no | Date the record was written, `YYYY-MM-DD`. `record` sets it to today. |
| `links` | no | Edges to other records as `rel:id`. See [Links](#links). Each target must exist. |
| `supersedes` | no | Ids of the records this one replaces. Each must exist and must not be this record. `record` fills `source`, `ref` and `paths` from them when it is not given one: see [Superseding](#superseding). |
| `paths` | no | Files, folder prefixes or `*` globs, relative to the repo, `/` separators, no `..`. Packs for tasks that touch them include the record, and `check` flags it when they change. |
| `tags` | no | Lowercase letters, digits and `-`. Risk tags change routing, the guard and review (see below). |
| `subject` | no | A short key for what a decision or contract settles. Two active ones must not share a subject, unless one `depends_on` the other: it extends it. A call whose subject matches an active decision is settled by it. |
| `ref` | no | A tracker reference, such as `LIN-123`, `#45` or `AB#678`. Verify adds it to commits when `[trackers]` is set. |
| `source` | no | Where an imported record came from, as `path[@key[~n]]#hash`: the file, the section key when one file gives several records, and a content hash. Import uses it to skip unchanged files and supersede changed ones. `record` takes it from `--source` or, on a superseding record, from the records it replaces: see [Superseding](#superseding). |
| `check` | controls only | The command `verify` runs to enforce the control. |
| `severity` | controls only | `error` fails verify; `warn` only reports. |
| `confidence` | assumptions only | 0 to 1. Required on assumptions. |
| `leash` | assumptions only | The number of tasks that may build on the assumption before it is accepted or rejected. At least 1. Required on assumptions. |

Any other key is an error. The body is Markdown, at most 8 KB. Split a longer record.

`ktb doctor` counts invalid files and `ktb check` reports each one as an `invalid` error. Every other command skips them.

### Superseding

A record written with `supersedes` keeps what ties the old one to the repo. For each of `source`, `ref` and `paths` that the call does not set, `record` takes the value from the superseded records of the same kind:

- `paths` are merged, in the order the records are named.
- `source` and `ref` carry when those records hold one value between them. Two different sources leave the field empty.
- `source` goes to one live record only: a second record that supersedes the same one (a split) is written without it.
- A record of another kind is not read: a decision that supersedes an intent does not take the intent's source.

`--fresh` (`fresh: true` in a tool call) writes only what was given; it only matters with `supersedes`. Title, body, tags, links and subject are never copied.

So the record that replaces an imported one is still found by its `source`, and the next `ktb import` reads it as that document's record: unchanged while the file is, superseded when the file changes.

### Links

| Rel | Use it when this record |
| --- | --- |
| `implements` | carries out the target, such as a decision or contract that delivers an intent |
| `depends_on` | rests on the target, so the target changing may make this record wrong. `plan` links each assumption to its intent this way |
| `touches` | changes what the target covers without resting on it, such as a decision that alters a contract |
| `verified_by` | is proven by the target, such as a control or an intent whose acceptance checks test it |

Ktesio Build treats all four as edges in one graph: packs pull in linked records, `recall --from ID --edge REL` walks them, and `check` reports a link to a missing record as `broken-link`. `supersedes` is walked as an edge too.

### Risk tags

- `security`, `auth`, `money`, `payment`, `migration`, `public-api`, `schema` and `data` keep a task on balanced or deep.
- Those plus `dependency` and `contract` mark a call as hard to undo. The guard then asks sooner, and an assumption it does make gets a short leash.
- All of those except `data` add the security lens to review.

### Status tags

`status` reads three tags on an intent: `status-done` (done), `status-on-hold` (held: never built next) and `status-in-progress` (doing). `ktb import` writes them from the source tracker, with `status-open` for the rest, and `ktb record intent --supersedes ID --state open|in-progress|on-hold|done` restates an intent with another one. See [What's left](@/docs/how-it-works.md#what-s-left-and-what-s-next).

### Body

The first non-empty line is the summary `recall` shows, cut to 120 bytes. Make it state the point: the choice for a decision, the call for an assumption, the rule for a lesson. Then say why, and what would make you revisit it.

Intent bodies list acceptance checks as `ac1: ...`, `ac2: ...`. A test cites a check as `<intent-id>#ac1` in its name or a comment. With `require_ac_tests`, verify fails a task whose checks no test cites, unless it is a `docs` or `chore` task: its commit's `Ktesio-Checks:` trailer cites them. `plan` takes checks as `ac1` or `<intent-id>#ac1` of the plan's own intent (or one it superseded), and refuses ones the intent doesn't list and ones that name another intent.

A **goal** is an intent with `depends_on` links to other intents, its parts. The links are in build order. `ktb-shape` writes one for a broad ask such as "prepare the release", and `status` reports its progress (see [What's left](@/docs/how-it-works.md#what-s-left-and-what-s-next)).

## Generated files

- `.ktesio/cache/` is git-ignored and can be rebuilt with `ktb sync --full`.
- `.ktesio/learned/<member>.toml` holds routing outcomes shared with teammates. See [Learning](@/docs/learning.md).
