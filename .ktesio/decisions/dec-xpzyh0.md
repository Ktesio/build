+++
id = "dec-xpzyh0"
kind = "decision"
title = "Work a title says went elsewhere counts as given up"
created = "2026-11-30"
links = ["implements:int-xg0qss", "depends_on:dec-p06yfc"]
paths = ["crates/ktesio-model/src/util.rs"]
tags = ["check"]
+++

A title's mark is read after a `Deferred: ` prefix as after `Story N.M`. MOVED, HANDED TO and CHARTERED AS in capitals, opening the title or after an arrow, mean the work went elsewhere and count as given up; the mark names where it went. Elsewhere they are words, so `NOT CHARTERED` and `OPEN — A SUPERSEDED ...` stay live, and a plain status word after an arrow is not a mark. `NOT PURSUED` is read in the same places, opening (also after a `KEY:`), after an arrow, in a bracket, or ending the title set off by a dash or colon, no longer anywhere: `titled SUPERSEDED or NOT PURSUED` is a phrase. An epics heading's mark, any mark, drops its story, so import and `check` agree; `status_dropped` is unchanged, since `Moved to review` is a live status.
