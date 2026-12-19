+++
id = "dec-bgpptc"
kind = "decision"
title = "Stale import records follow the selected document path and section"
created = "2026-12-19"
links = ["implements:int-07m5bx", "depends_on:dec-rfahbx", "depends_on:dec-kkf3wf"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/tests/import_stale_paths.rs"]
tags = ["import"]
subject = "import-stale-paths"
+++

A skipped story can share its name with a story in another folder. Restrict skipped files to the same --only paths as the items. Match live records against the full repo-relative document path that import already reports, resolving equivalent spellings in older sources. Ignore the hash and keep the section key when checking for removed sections. A record already kept or replaced by compare, including a move, needs no advisory or further path resolution. Both the preview and the write use that comparison.
