+++
id = "int-q1x88q"
kind = "intent"
title = "A link to a superseded record is followed to its live head"
created = "2026-11-30"
+++

A link names a record as it was when written. Once that record is superseded (restated with `--state`, rewritten, re-imported), every reader follows the link along the supersedes chain to the live head, so an epic restated part by part keeps its stories and nothing needs a rewrite of the epic. Reported from a repo on 0.0.12: an epic's `depends_on` named a story restated in progress, and the walk and the import both read the dead version.

ac1: `recall --from ID --edge depends_on` reaches the live head of a link target that was superseded, through a chain of restatements, and not the superseded id; the record whose link was followed lists it in `followed` as `depends_on:<old> -> <head>`; a walk from the superseded id still reaches what links it.
ac2: a pack for a record whose link names a superseded record includes the live head.
ac3: `status` counts a goal's part by the live head of its `depends_on` link.
ac4: an import reads a stored link to an older version of a part as one to the part's live record: an epic whose source differs only in its hash stays `same`, and a dry run's changes for a rewritten epic do not list the head as added nor the older version as removed.
ac5: a stored link to a record that is no version of the part still differs: the import reports the item changed.
ac6: `check` still reports a choice whose `depends_on` names a superseded choice on the same topic as contradicting the live head, since what it rests on changed.
