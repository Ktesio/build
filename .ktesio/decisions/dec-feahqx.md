+++
id = "dec-feahqx"
kind = "decision"
title = "status carries next always and left on request, not a new tool"
created = "2026-11-28"
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-model/src/ops.rs"]
tags = ["mcp"]
subject = "status-next"
+++

`status` returns `next` {action, cmd, why} every time and `left` on request (`ktb status --left`). Gap signals (markers, skipped tests, unchecked boxes, missing release files, an import source) are read only for `left` or when there are no intents. kb-help shows `next` instead of its own rules. Why: every session already calls status first, and dec-kj73v6 caps the tool count.
