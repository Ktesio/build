+++
id = "dec-24evtr"
kind = "decision"
title = "The body cap stays for restatements; record names how to split each kind"
created = "2026-12-01"
links = ["implements:int-kvgpxf"]
paths = ["crates/ktesio-model/src/record.rs"]
tags = ["records"]
+++

The 8 KB body cap stays, for every kind and for restatements too. What changes is what `record` says past it, and the docs: a split already works for any kind with the links records have.

- A decision (or contract, lesson, any kind but intent) splits by moving a part that stands alone into its own record, with the same `paths` and its own `subject` or none, and linking to it with `depends_on`. A pack for those files finds both (a pack by id hops one link only from the records it names), `check` sees no contradiction, and `recall --from ID --edge depends_on` lists it.
- An intent splits into intents it depends on, as a goal holds its parts.
- A record that supersedes is told it needs only what is true now: the records it supersedes keep the history, which `recall --from ID --edge supersedes` walks.

Not chosen: lifting the cap for a record that supersedes (restatements would grow without end, and packs carry them whole), a record that restates only a delta of the one it replaces (every reader would have to join the chain), or decision parts joined by `recall --full` (a new link kind for what `depends_on` already does).
