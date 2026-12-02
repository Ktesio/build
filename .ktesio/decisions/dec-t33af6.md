+++
id = "dec-t33af6"
kind = "decision"
title = "Ledger entries are keyed by their opening and hashed whole"
created = "2026-12-02"
links = ["implements:int-n84m8s", "depends_on:dec-ggk330"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-deferred-keys"
+++

A deferred-work entry's key is the start of its title and a hash of its opening: the first sentence of its first line, or a `source_spec:` line with its `summary:` sentence, read without emphasis, case or a closing stop, so a status after it reads as a change to the entry, not a new one. Entries inserted, moved or removed around it leave it alone; `~n` is left for entries that open the same. Its hash reads the whole entry. Its record keeps the entry whole up to 1,800 bytes, else the first 1,200 and the last 500, where status lines go, with a note. A `## Deferred from:` heading is not given the label twice. Records keyed the old way (37 characters, then `~n`) are found by what they hold: by the hash the old import gave the entry, then by the one record under the old key, live or given up, whose text holds the entry's opening. One found by hash whose entry the 600-byte cut did not reach stays `same` under its id; the others are superseded once, and `check` reads them alike. A `CLOSED`, `RESOLVED` or `LANDED` whose own sentence says part stays open (`stays open`, `remains open`, `still open`, `left open`, `open for`) does not close the entry; `except` alone, or an open part moved to entries of its own in a later sentence, does. Why: one inserted section read as 23 changed and 2 new entries, and a status line past 600 bytes was lost. Not chosen: a key from the whole text, which a status line would change, and keeping an old record whose cut may hide a change.
