+++
id = "dec-tc2cgn"
kind = "decision"
title = "Move writers take a lock and re-check; sync keeps pending moves in its mark"
created = "2026-12-05"
links = ["implements:int-qn0s8w", "depends_on:dec-m4b1kp"]
supersedes = ["dec-n6nd8d"]
paths = ["crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/status.rs"]
subject = "status-moves"
+++

Every move writer (sync, verify --commit, plan, record --state, a stopped task) writes under `.ktesio/cache/moves.lock` (create-new, waits 30 s, a lock older than 120 s is taken over, removed on drop) and, holding it, reads the records again: a move whose intent record is no longer live, or no longer tagged with the status it moves from, is dropped. sync holds the lock for its whole run. `due` moves only the head `heads` follows of a fork (two live records superseding one).

The sync mark `.ktesio/cache/moved` is a full commit id (40 or 64 hex, else read as a first run), then one line per move sync wrote that is not committed yet: `<id> <from-id> <from> <to> <event> <commit|->`. A listed move missing from the tree is written again (same event and commit) if its intent is still live in `from`; a committed one is dropped after the window that holds its commit is read. A listed move entered its status at the mark, not at the commit that added it.

A live intent whose record is not in HEAD as it is is read against the record of its chain HEAD holds: the same status there and it is evaluated (entered where that record did); another status, or none committed, and it entered after HEAD, so the window moves nothing. Facts at an entry commit inside the window are read only for intents whose status has moves, for at most 8 commits; past that such an intent sees no event.

`Statuses::try_load` errors on an unreadable or invalid ktesio.toml (no file: the built-in four); the move hooks use it, so a broken table shows as an error or a plan warning. `strip_moved` and `moved_of` read only the last non-blank line, only on records tagged moved-by-ktb, and `moved_of` needs the `status-<to>` tag. `Move.at` is `Move.commit`.

Not chosen: deterministic move ids (ids stay random, dec-4c7gnw), so two clones can still each write a move for the same intent and event; after a merge both are live. due then moves only the newer, but both count as active until a person supersedes one; check does not flag it yet.
