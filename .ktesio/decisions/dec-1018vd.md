+++
id = "dec-1018vd"
kind = "decision"
title = "digest text is Markdown tables that also read in a terminal, with suggested actions last"
created = "2026-12-02"
links = ["implements:int-zcfdj6", "depends_on:dec-3b1bjt"]
paths = ["crates/ktesio-verify/src/digest_text.rs", "crates/ktesio-verify/src/digest.rs"]
tags = ["digest"]
subject = "digest-text"
+++

`render` in `digest_text.rs` writes `text` as Markdown: a bold line per section with its count and what it asks, then a table whose columns are padded to one width, so the same text reads unrendered in a terminal. An empty section is left out; the first line always says the period. Why: agents show `text` verbatim and chat renders it as Markdown, where the old two-space indents vanished, a commit subject ran to a paragraph and every drift line repeated its path.

- Cells: ids, paths and commands are in backticks. A subject over 72 characters, or a title or message over 56, is cut as commit subjects are (dec-3b1bjt: on a clause, else a whole phrase) and ends in `…`; a Conventional Commits type is kept and the cut made after it. `|`, `*` and a `<` that opens a tag are escaped. Not chosen: always cutting at the first clause, which shortens titles that fit.
- Drift: `stale` and `ref-changed` findings are one table grouped by their changed files, the file shown once, groups in path order and records in title order (ids are random). The other kinds are a second table, errors first. `check` passes the files and titles in fields that are not serialized, so `check --json` is as it was. Paths are never cut, so this table can pass 100 columns.
- Lists: 10 commits, 10 assumptions, 8 records over files, 5 other findings, 5 questions. A list cut short says how many more and the command that lists them.
- Suggested actions: at most five, in this order: a spent leash, drift, open questions, failures to learn from, open assumptions when no leash is spent, a rolled-back share of 10% or more, a planning share over 50%. Each names a command or skill that exists, and only what the digest holds gets one; with none, one line says so. The two shares are picked, not measured.
- JSON: only `text` changed. No `actions` field: each action follows from fields already in the reply, and a second copy would add tokens to every digest.
