+++
id = "int-nf3017"
kind = "intent"
title = "A ledger paragraph that introduces its list by a range is not an entry"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

ac1: A bold-led ledger paragraph whose bold lead names a range of labels (`N1..N6`, `R2–R5`, `N-1..N-6`) and whose next non-blank line opens a column-0 list with the first label (`- **N1** — …`) is not an entry; the list items are.
ac2: A bold-led paragraph stays an entry when a list comes later, when the list after it does not open with the range's first label, or when its lead names no range.
