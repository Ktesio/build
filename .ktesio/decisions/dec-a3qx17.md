+++
id = "dec-a3qx17"
kind = "decision"
title = "Import maps source words to the repo's statuses and adopts BMAD's legend on a first import"
created = "2026-12-05"
links = ["implements:int-qn0s8w", "depends_on:dec-hyny2d", "depends_on:dec-72gsfv", "depends_on:dec-yr26bg"]
paths = ["crates/ktesio-cli/src/import.rs"]
subject = "import-statuses"
+++

Import matches each source status word to a status the repo defines, by name, then by alias: case-folded, `_` and spaces read as `-`, and the word's leading words, longest opening first (`state_word`). A word no name or alias matches gives no status tag and is counted in `statuses.unmatched`; it is never guessed into a status.

A first BMAD import into a repo with no `[[status]]` (no sourced records yet, no `--only`, a sprint-status.yaml with stories) adopts the Story Status legend of its STATUS DEFINITIONS block, else BMAD's documented five, as the repo's statuses, written to ktesio.toml before any record. A repo that already has `[[status]]` keeps its table. `--no-statuses` and SpecKit keep the built-in four.

Not chosen: keeping the norm_status guesses (backlog-like words mapped to open, in-progress, on-hold, done) in a repo that defines its own statuses. A guess puts a tag on a record the team never named, and `next` then acts on it.
