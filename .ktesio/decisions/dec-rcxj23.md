+++
id = "dec-rcxj23"
kind = "decision"
title = "Import maps source words to the repo's statuses and adopts BMAD's legend on a first import"
created = "2026-12-05"
links = ["implements:int-qn0s8w", "depends_on:dec-hyny2d", "depends_on:dec-72gsfv", "depends_on:dec-yr26bg"]
supersedes = ["dec-sq1xxw", "dec-a3qx17"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["import"]
subject = "import-statuses"
+++

Import matches each source status word to a status the repo defines, by name, then by alias: case-folded, `_` and spaces read as `-`, and the word's leading words, longest opening first (`state_word`). A word no name or alias matches gives no status tag and is counted in `statuses.unmatched`; it is never guessed into a status.

A first BMAD import (no sourced records yet, no `--only`, no existing `[[status]]`, a sprint-status.yaml with development_status) adopts the `Story Status` list of its STATUS DEFINITIONS comment block, else BMAD's documented five (backlog, ready-for-dev, in-progress, review, done), as the repo's statuses. Flags by name: in-progress active, review next=false, done done=true. The tables are appended to ktesio.toml before any record is written, so records carry those tags from the start; the rest of the file is untouched. A repo that already has `[[status]]` keeps its table, matched against and never rewritten; a table that does not read is an error. `--no-statuses` and SpecKit imports keep the built-in four. Tests that import BMAD trackers with built-in words pass --no-statuses.

Adoption guards: status names are validated; dropped words and bad names are left out and listed in `statuses.left_out`; the table is validated before writing and never written if it would not load; more than 16 entries falls back to BMAD's five; a note says so when no adopted status is done; `statuses.needs_ktb` says older ktb refuses the repo once the table is written, with the older-ktb warning in the text output; a skipped adoption (existing table, a tracker with no story key, `--only`, sourced records) gets a note; a tracker must list a story key for adoption to run.

Matching: a source value is read after stripping leading symbols and closing marks, and an opening (longest first) counts only when what follows is empty or a separator, so a word glued to more text is unmatched. Deferred-work entries' own words map by kind (done: first done status; in-progress: first active; open: first with no flags and not held; dropped stays history), none when none fits, never unmatched. An empty `statuses.unmatched` is omitted, and the statuses report is absent when all its parts are empty and it has no notes.

Not chosen: keeping the norm_status guesses (backlog-like words mapped to open, in-progress, on-hold, done) in a repo that defines its own statuses. A guess puts a tag on a record the team never named, and `next` then acts on it.

Supersedes dec-sq1xxw and dec-a3qx17, which decided the same thing.
