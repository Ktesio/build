+++
id = "int-kvgpxf"
kind = "intent"
title = "record says how to split a body over the cap, for a decision that supersedes too"
created = "2026-12-01"
paths = ["crates/ktesio-model/src/record.rs"]
tags = ["records"]
+++

A decision restated at each importer version grew past the 8 KB body cap, and `record` said only "split the record", which names no way to split a decision that supersedes another.
ac1: a record that supersedes and is over the cap is refused with its size, a line that the superseded records keep the history, and how to split its kind: move a part that stands alone into its own record with the same paths and link to it with `depends_on`. A record that supersedes nothing gets no history line.
ac2: an intent over the cap is told to move sections and their checks into intents it depends on, as a goal holds its parts.
ac3: that split holds together: the restatement supersedes the old decision and depends on the part, `check` finds no contradiction, a pack of the restatement, or of a file both cover, brings the part, and `recall --from <it> --edge supersedes` reaches the old one.
