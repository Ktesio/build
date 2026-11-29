+++
id = "dec-rfahbx"
kind = "decision"
title = "Imported records name the real path; without BMAD's settings import reads where its records came from"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-paths"
+++

An imported record's `source`, and its body's Source or Full text line, give the real path inside the repo with symlinks resolved; the reply's `links` field lists each symlink that was read through, and one that leads outside the repo keeps its own name. A story whose record under an old name was already superseded stays settled under its real path. When BMAD's settings name no place (cleanup removes them), import also reads where its live `bmad` records came from, never the repo root. Why: a repo pointed `_bmad-output` at its real BMAD output so import could read it again, 265 records then named `_bmad-output/...`, and the next import superseded each with a twin.
