+++
id = "dec-5cn91n"
kind = "decision"
title = "check compares a ref document with the commit that added the record"
created = "2026-12-01"
links = ["implements:int-xenp4z"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

A `ref` that names a Markdown or text file in the repo, not a symlink (`path`, `path@Heading`, `path#anchor`), is a document the record restates. `check` compares that file with its text in the commit that added the record (one `git log` for all such records, one `git show` per file and commit): the section after `@` (none when the file did not have it), else the one heading that reads as the record's title, else the whole file. A difference is a `ref-changed` warning, one per file, naming its records. Touched scope: only files changed since `HEAD`; `--all`: every file. Left out: imported records (`source-changed` covers them), done intents, `history` records and records not committed. Not chosen: a hash stored at record time, which records already written lack; commit dates, which miss a same-day edit and flag records written after it. Why: a PRD check rewritten after its intent was written by hand gave no finding.
