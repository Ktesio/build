+++
id = "int-9ej7y4"
kind = "intent"
title = "Import reads a lettered story number as its own"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A re-import copied stories 8.1 and 8.1a to 8.1d of one epic: their sections all read as 8.1, and the lettered story files had no number.

ac1: A story number keeps its letter suffix (8.1a) in a heading, a title and a file name; 8.1 never equals 8.10 or 8.1a.
ac2: A lettered story section goes to its own story file, and 8.1 to its one live intent without a source, as other numbers do.
ac3: A superseded intent is never a candidate for a story.
