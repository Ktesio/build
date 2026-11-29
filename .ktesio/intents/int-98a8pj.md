+++
id = "int-98a8pj"
kind = "intent"
title = "A superseding record keeps its source, ref and paths"
created = "2026-11-29"
paths = ["crates/ktesio-model/src/ops.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["records"]
+++

`ktb record --supersedes` wrote none of the old record's `source`, `ref` or `paths`, so a script that finds a document's records by `source` lost the replacement while the superseded record stayed on disk.
ac1: a record that supersedes records of its own kind takes `source`, `ref` and `paths` from them, for each field it does not set itself.
ac2: `--fresh` (`fresh` in a tool call) writes only what was given.
ac3: `ktb record` takes `--source`, as the tool call does.
ac4: import reads a replacement that kept its source as that document's record: same until the file changes.
