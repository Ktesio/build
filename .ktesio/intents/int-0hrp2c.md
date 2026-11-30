+++
id = "int-0hrp2c"
kind = "intent"
title = "An import dry run says what each rewrite changes"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["import"]
+++

ac1: Each `changed` item in an import reply has `changes`: `depends_on` ids added and removed, and linked records that are rewritten too.
ac2: `changes` lists checks added and removed, read without their `acN:` number or `(line N)`.
ac3: `changes` says when the title or the text outside the checks differs, or only line numbers (`lines`), and which tags were added or removed; each list holds five at most and `more` counts the rest per list.
ac4: The text output prints one line of changes under each changed item, and the import reports the same `changes` as its dry run.
