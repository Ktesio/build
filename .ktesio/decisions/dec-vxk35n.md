+++
id = "dec-vxk35n"
kind = "decision"
title = "Import sources name the real file; with no BMAD config, folders come from the records"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-paths"
+++

The path in `source`, and in a body's Source or Full text line, is the file's real path under the repo root: symlinks are resolved, and only a file whose real path is outside the repo keeps the name it was read by. The reply's `links` names each symlink read through. When BMAD's config names no folder (cleanup removed it), import reads the folders its live `bmad` records came from, next to the `_bmad-output/` fallback: a story's folder as a story folder, `prds|architecture|briefs/<name>/` by its planning folder, anything else as a document folder. Nothing new is stored: the folders come from committed records, so every clone reads the same ones. Why: a repo whose config was gone got a `_bmad-output -> docs/_bmad` symlink so import could find its documents; 265 records then named `_bmad-output/...`, which git has no file for, every one was superseded by a twin on the next import from the real folder, and a replacement written by hand got a second live intent. A warning for a source path that does not exist was not added to `check`: a repo that deletes its old documents after migrating would carry it for good.
