+++
id = "int-mj0dnw"
kind = "intent"
title = "check names files that cite a superseded record, with the id to cite"
created = "2026-12-03"
paths = ["crates/ktesio-verify/src/citations.rs", "crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

Repos cite record ids in comments and docs; when a re-import or a restatement supersedes those records, `check` names each file that still cites the old ids and the ids to cite instead (#199).
ac1: `ktb check --all` gives one `stale-citation` warning per tracked file outside `.ktesio/` that cites a superseded record id, naming each such id with its first line and the live head at the end of its supersedes chain
ac2: by default it reads only the files changed since `HEAD`, plus every tracked file for ids whose head is a record changed since `HEAD`, so a re-import or a restatement not yet committed names the files to update
ac3: documents a record was imported from or names in `ref`, dated documents (an ISO date in the path, or a `date` key in front matter), changelogs and paths in `[check] keep_citations` get none; neither do live ids, ids inside a longer word, binary files, symlinks or files over `[index] max_file_kb`
ac4: the `check` tool's schema is unchanged
