+++
id = "dec-16ye7s"
kind = "decision"
title = "first in table order"
created = "2026-12-09"
links = ["depends_on:int-qn0s8w"]
supersedes = ["asm-ccj9r4"]
paths = ["crates/ktesio-model/src/lib.rs", "crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/record.rs"]
tags = ["import", "mcp", "migrate", "naming", "records", "release", "run", "schema", "test"]
+++

moves.rs takes the first event in the on table order; one per intent, no chains

one move per event per intent: the first event in the status's table order wins and moves never chain

Assumed: first in table order
