+++
id = "asm-ccj9r4"
kind = "assumption"
title = "first in table order"
created = "2026-12-04"
links = ["depends_on:int-qn0s8w"]
paths = ["crates/ktesio-model/src/lib.rs", "crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/record.rs"]
tags = ["import", "mcp", "migrate", "naming", "records", "release", "run", "schema", "test"]
confidence = 0.9
leash = 2
+++

one move per event per intent: the first event in the status's table order wins and moves never chain

Assumed: first in table order
