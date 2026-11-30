+++
id = "int-8aav6b"
kind = "intent"
title = "A deferred entry marked given up arrives as history"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A deferred-work entry whose summary opens `SUPERSEDED …`, `MOVED to …`, `HANDED TO …` or `CHARTERED as …` came in tagged `status-open`, so it stayed in what is left.
ac1: such an entry arrives tagged `status-dropped` and superseded by its own history decision, as a story marked given up does; this wins over a done marker.
ac2: an entry that only uses such a word (`NOT CHARTERED`, `OPEN — A SUPERSEDED ...`) keeps its open or done status, as before.
ac3: a second import of the same ledger finds nothing new, and one over records an earlier version left open supersedes them.
