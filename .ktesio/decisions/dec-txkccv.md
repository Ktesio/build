+++
id = "dec-txkccv"
kind = "decision"
title = "A resolved: line with what landed and a date closes a ledger entry"
created = "2026-12-03"
links = ["implements:int-3j34px", "depends_on:dec-1875qm"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-model/src/util.rs"]
tags = ["import"]
subject = "import-deferred-resolved"
+++

A deferred-work entry is done when a line of it opens with the label `resolved:` in any case (after a list marker or emphasis) and says what landed with an ISO date, read with the lines that carry it on up to a blank line, a list marker or another `key:` label; `Resolved` and a date opening a line counts too. `Resolved` and a date at the margin under a paragraph entry is that entry's status line, not an entry. The partial rule of dec-1875qm applies: a `resolved:` whose own sentence keeps part open leaves the entry open. A longer label (`resolved-in-part:`), the label with no date, only a date, a date after today or one inside a path, one opening with a word such as `not` or `once`, and the word inside a sentence do not close it. In a split entry the line closes the item it sits under; after a blank line, the last item, as a status line does. Why: Hekma closes entries with a trailing `resolved:` line and keeps them listed, and 58 of them imported as open (#201). Not chosen: the word `resolved` anywhere, which prose uses for open work too.
