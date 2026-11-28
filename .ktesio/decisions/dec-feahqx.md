+++
id = "dec-feahqx"
kind = "decision"
title = "status carries next always and left on request; no tenth tool"
created = "2026-11-28"
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/ops.rs"]
tags = ["mcp"]
subject = "status-next"
+++

`status` gains `next` {action, cmd, why} in every reply and `left` when asked (`status {left: true}`, `ktb status --left`). Tree signals for a repo without intents (markers, skipped tests, unchecked boxes, missing release files, an import source) are read only for `left` or when there are no intents, in one `git grep`. kb-help shows `next` instead of keeping its own rules. Why: dec-kj73v6 keeps nine tools under the schema budget, and every host session already calls status first.
