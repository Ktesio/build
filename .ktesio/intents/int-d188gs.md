+++
id = "int-d188gs"
kind = "intent"
title = "A title over 120 bytes is refused, never cut into the body"
created = "2026-12-11"
paths = ["crates/ktesio-model/src/ops.rs"]
tags = ["record"]
+++

`ktb record` cut a title over 120 bytes at a word, ended it with `...` and opened the body with the cut-off rest, as in `...purge drill mirror)` (#273). Readers of the body met a fragment ahead of its own first line. The reply's bare `"moved": N` counted those bytes and explained nothing (#269).
Out of scope: import, which still cuts a long document heading.
ac1: `ktb record` with a title over 120 bytes fails with a usage error that names the limit, and writes nothing.
ac2: a title of more than one line is refused the same way.
ac3: the `record` MCP entry refuses both alike.
ac4: a title of exactly 120 bytes is written whole with the body as given, and the reply has no `moved`.
ac5: plan's refusal of a goal over 120 bytes given as the intent id names a command `record` takes: the goal in the body, under a title cut from it.
