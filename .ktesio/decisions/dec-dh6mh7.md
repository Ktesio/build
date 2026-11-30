+++
id = "dec-dh6mh7"
kind = "decision"
title = "A ledger lead that names its list by a range is not an entry"
created = "2026-11-30"
links = ["implements:int-nf3017", "depends_on:dec-ggk330"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

Beside dec-ggk330's list in it or `:` before one, a bold-led paragraph is not a ledger entry when its bold lead holds a range of one label (`N1..N6`, `R2–R5`, `N-1..N-6`, `N1..6`) and its next non-blank line opens a column-0 list whose first item starts with the range's first label. Why: `**NITS — N1..N6 (from the review).**` ended with a bracket, not a colon, so it became an entry beside its six items. Two signals, so a paragraph with a list after it is not dropped on the list alone. Not chosen: any paragraph right before a list.
