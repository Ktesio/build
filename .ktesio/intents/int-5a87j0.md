+++
id = "int-5a87j0"
kind = "intent"
title = "check names a supersedes chain that forks into more than one live record"
created = "2026-12-10"
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

Branches that each restated or re-imported a record leave two live records superseding it; heronis.run had 11 such forks, and `check` said nothing (#250). A link to the forked record reads as the newer branch only. A record linking a superseded record was not flagged either, and re-pointing the link looked like it would orphan the citations of its id (#253).
ac1: `ktb check`, in both scopes, gives one `forked-chain` warning per record that two or more records supersede and whose chains end in more than one live record, two of them of one kind with the same title or from the same source document, naming the record, every live record it ends in (with the record it is reached by when that is another), the one a link to it reads as, and the live records whose links name it or a record it superseded
ac2: the warning gives the way out, one record that supersedes every live end (`ktb record <kind> --title "…" --supersedes A --supersedes B`, its body on stdin); once it is written the warning is gone, and an intent written with one end's body word for word keeps the test citations of that end's id
ac3: a fork whose chains end in one live record, a split into parts with other titles where one part holds the source, an assumption two decisions settle, and a link to a superseded record whose chain ends in one live record, get no finding
ac4: an intent superseded by one with its body word for word and other links keeps the test citations of its old id, so re-pointing a link orphans none
