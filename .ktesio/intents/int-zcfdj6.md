+++
id = "int-zcfdj6"
kind = "intent"
title = "digest text is Markdown: a table per section, then suggested actions"
created = "2026-12-02"
paths = ["crates/ktesio-verify/src/digest.rs", "crates/ktesio-verify/src/digest_text.rs"]
+++

`ktb digest`'s `text` reads badly where it is shown. Agents show it verbatim and chat renders it as Markdown: the two-space indents vanish, a commit subject can be a paragraph, every drift line repeats the same path, and a heading says neither how many nor what to do. Seen on a migrated repo with 37 commits and four records over one changed file.

- ac1: each section opens with a bold line that holds its count and what it asks; a section with nothing in it is left out, except the first line, which always says the period.
- ac2: built commits, assumptions, drift, open questions, failures to learn from and cost are Markdown tables whose columns are padded to one width, so the same text reads in a terminal.
- ac3: ids and paths are in backticks; a commit subject or record title too long for its cell is cut at its first clause, else at a word, and ends in `…`.
- ac4: records over changed files are grouped by file: the file shows once for the records under it.
- ac5: a list cut short says how many more there are and the command that lists them.
- ac6: the text ends with at most five numbered suggested actions, each a command or skill that exists and the reason for it, worked out from the digest's own fields; with nothing to do, one line says so.
- ac7: every JSON field but `text` is as it was.
