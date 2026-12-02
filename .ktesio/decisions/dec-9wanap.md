+++
id = "dec-9wanap"
kind = "decision"
title = "Deferred entries touch their spec, split grouped items and keep status lines after a blank line"
created = "2026-12-02"
links = ["implements:int-m6dzpw", "depends_on:dec-1875qm"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-deferred-items"
+++

A deferred-work entry links the intent it came from with `touches`: the document its `source_spec:` names by path, else the one document its section heading names by file name or story number. Not `depends_on`: an intent with no checks reads done once what it depends on is, so an open deferral would close with its story. The link joins the entry's hash, so each linked record is written once more. Ledgers are read after every other document so the target is known. An entry with two or more `summary:` lines, or a list entry that is a bold label alone over nested bullets, is one intent per item; the first keeps the entry's key (dec-1875qm), so the old record is rewritten, not left live. An indented paragraph under a list entry, and a paragraph at the margin opening with a status word and an ISO date, belong to the entry before them across blank lines; such a line with no entry before it is listed in `orphans`. A bold paragraph opening with a status word and a date is that kind of line, not an entry of its own, and a trailing `DONE 2026-11-01: everything above` closes only the entry before it. Nested bullets split at their shallowest depth; a loose list is not split, and a split entry's first item is read against the record an older import wrote for the whole entry. Why: heronis.run's deferrals could not be reached from their stories, a grouped entry closed whole, and two indented status lines were lost (#175, #176, #177). Not chosen: reading which item a trailing status line names, which needs prose matching.
