+++
id = "int-98a8pj"
kind = "intent"
title = "Superseding keeps the source, ref and paths"
created = "2026-11-29"
paths = ["crates/ktesio-model/src/ops.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["records"]
+++

`ktb record --supersedes` dropped the old `source`, `ref` and `paths`, so anything that looks a document up by `source`, import included, lost the replacement.
ac1: the replacement takes `source`, `ref` and `paths` from what it supersedes of its own kind, each only when the call leaves it empty.
ac2: `--fresh` (`fresh: true` over MCP) writes only what was given.
ac3: `ktb record` takes `--source`, as MCP's `record` does.
ac4: import reads a replacement that kept its source as that document's own: same until the document changes.
