+++
id = "dec-6j0jxq"
kind = "decision"
title = "check warns about a forked supersedes chain, not about each link to a superseded record"
created = "2026-12-10"
links = ["implements:int-5a87j0", "depends_on:dec-9f1y6f"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

A record that two or more records supersede, whose chains end in more than one live record, two of one kind with the same title or source document, gets one `forked-chain` warning; a split, whose second part `record` writes without the source, gets none. It names each live end, the one a link to it reads as, the records linking it or a record before it, and the `ktb record` line with a `--supersedes` per end that settles it. A warning: readers still follow one end. A link to a superseded record with one live end gets no finding, as readers follow it there (dec-9f1y6f); heronis.run has 384. To have such a link name the live id, supersede the linking intent with its body word for word: its old id's test citations still count. Not chosen: a finding per link; a link edited in place (records are never edited, dec-4c7gnw); a decision that retires one end as the way out, since a link would still follow the newer branch into it. Why: two branches restated the same entries (#250); a link was left stale for fear of its citations (#253).
