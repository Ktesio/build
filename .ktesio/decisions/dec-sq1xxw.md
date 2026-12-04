+++
id = "dec-sq1xxw"
kind = "decision"
title = "A first BMAD import adopts the Story Status legend as [[status]]"
created = "2026-12-04"
links = ["implements:int-qn0s8w"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs"]
+++

A first BMAD import (no sourced records yet, no `--only`, no existing `[[status]]`, a sprint-status.yaml with development_status) takes the `Story Status` list of its STATUS DEFINITIONS comment block, else backlog, ready-for-dev, in-progress, review, done, as the repo's statuses. Flags by name: in-progress active, review next=false, done done=true. The tables are appended to ktesio.toml before any record is written, so records carry those tags from the start; the rest of the file is untouched. Words the legend lacks go to statuses.unmatched. `--no-statuses` and SpecKit imports keep the built-in four; an existing table is matched against, never rewritten; a table that does not read is an error. Tests that import BMAD trackers with built-in words now pass --no-statuses.
