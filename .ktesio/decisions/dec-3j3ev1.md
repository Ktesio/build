+++
id = "dec-3j3ev1"
kind = "decision"
title = "Import sources name the real file; with no BMAD config, folders come from the records"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
supersedes = ["dec-vxk35n"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-paths"
+++

The path in `source`, and in a body's Source or Full text line, is the file's real path under the repo root: symlinks are resolved. The reply's `links` names the first symlink each document was read through. A link that leads out of the repo has no real path to record, so its records keep the link's name and `links` says so. A document whose record under an old name (a symlink's, a moved folder's) was already superseded stays settled under its real path, as it does under the same path. When BMAD's config names no folder (cleanup removed it), import reads the folders its live `bmad` records came from, next to the `_bmad-output/` fallback: a file under `prds|architecture|briefs/<name>/` gives its planning folder, a file in a folder named `prd`, `architecture`, `epics`, `stories`, `adr` or `decisions` gives the folder above it, a story elsewhere gives its folder as a story folder, anything else its own folder; never the repo root. Nothing new is stored: the folders come from committed records, so every clone reads the same ones. Why: a repo whose config was gone got a `_bmad-output -> docs/_bmad` symlink so import could find its documents; 265 records then named `_bmad-output/...`, which git has no file for, every one was superseded by a twin on the next import from the real folder, and a record replaced by hand got a second live intent. A warning for a source path that does not exist was not added to `check`: a repo that deletes its old documents after migrating would carry it for good.
