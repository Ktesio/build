+++
id = "dec-pkq7fp"
kind = "decision"
title = "Imported records pin their document to the commit holding the text read"
created = "2026-12-02"
links = ["implements:int-33y1ge", "depends_on:dec-rfahbx"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-pins"
+++

A record that import writes names its document `path at <commit>` (12 hex digits) on its `Full text:` and `Source:` lines when that commit's file holds the text read, so `git show <commit>:./<path>`, run where `ktesio.toml` is, finds it after the file is deleted. The commit is the first `--source-ref` that holds it (a tag of an archive the documents were restored from), then `HEAD`, compared by blob id (`git hash-object` against `git ls-tree`). Only lines naming the record's own document (the path in its `source`) are pinned or read as pins. A document none holds keeps its plain path and is listed in `unpinned`. The pin is added only when a record is written: no hash reads it, and live records are compared with it taken out, in `import` and in `check`, so records written before stay `same` and a moved `HEAD` rewrites nothing. Not chosen: `HEAD` alone, which leaves documents restored from an archive with no pin; the last commit that touched each file, which needs the history walked; rewriting every record once to pin it.
