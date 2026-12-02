+++
id = "int-mn8z2w"
kind = "intent"
title = "Superseding says what it took, and an empty ref drops it"
created = "2026-12-02"
links = ["depends_on:int-98a8pj"]
paths = ["crates/ktesio-model/src/ops.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["records"]
+++

`ktb record --supersedes` took the old record's `ref` without a word, even when the new record was about something else, and an empty `--ref` could not drop it.

ac1: a superseding record's reply lists in `inherited` each field it took from the superseded records (`ref`, `source`, `paths`), and only those; nothing taken, no `inherited`.
ac2: `--ref ""` (`"ref": ""` over MCP) writes the record with no `ref`, while `source` and `paths` still carry.
ac3: on a terminal, `record` prints one line naming what it took and how to drop it.
