+++
id = "dec-c47c93"
kind = "decision"
title = "Resolve links before parent steps in imported source paths"
created = "2026-12-19"
links = ["implements:int-07m5bx", "depends_on:dec-bgpptc", "depends_on:dec-kkf3wf"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/tests/import_stale_paths.rs"]
tags = ["import"]
subject = "import-source-parent-steps"
+++

A record naming docs/link/../stories/x.md can refer to team/stories/x.md when docs/link points at team/archive. Collapsing the parent step first made an unrelated story look like a move and superseded the record. For paths containing a parent step, resolve each directory in order and require it to stay inside the repo. Only a missing final file in a resolved folder can support a move. Skip ambiguous paths, including dangling links. Folder discovery, move matching and stale advisories share this rule. Ordinary source paths keep their existing lookup cost.
