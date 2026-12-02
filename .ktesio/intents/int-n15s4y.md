+++
id = "int-n15s4y"
kind = "intent"
title = "record names the link relations it accepts"
created = "2026-12-02"
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-cli/src/help.txt"]
+++

A link whose relation is not one ktb knows was refused with `must be rel:id, rel in a|b|c|d`, which reads as a shape rule, and `ktb record --help` named no relation, so the accepted ones were found by trial (#174).

ac1: a link whose relation is not in `RELS` is refused (exit 2 on the CLI, `isError` from the MCP `record` tool) with `unknown relation "<rel>"; use one of` and every entry of `RELS`, the same text on both.
ac2: a relation that is a near miss of one entry (`implement`, `Depends-On`) is also told that entry as the closest.
ac3: a link with no `:` or with an id that is not a record id keeps the `must be rel:id` refusal.
ac4: `ktb record --help` and `ktb help` name every entry of `RELS`.
