+++
id = "int-yt811w"
kind = "intent"
title = "Evaluate retrieval on separate topic families and keep useful alternatives distinct"
created = "2026-12-20"
+++

Compare ranking experiments on mixed kinds and distinguish a governing rule from an incidental mention.
Out of scope: altering the pinned benchmark, opening the sealed sample during development or changing search behavior.
ac1: Validate disjoint development and sealed families, all four record kinds, active targets and fixed dataset hashes before scoring.
ac2: Report reciprocal rank and hits by source and kind, plus obsolete claims separately. Never index the questions.
ac3: A separate reviewed score accepts only the approved alternative for Q8, preserves Q44 and leaves primary scores unchanged.
