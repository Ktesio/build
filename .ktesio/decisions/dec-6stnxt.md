+++
id = "dec-6stnxt"
kind = "decision"
title = "The recall floors apply to one pinned commit; records added later are only reported"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-knhkz7"]
supersedes = ["dec-q290fg"]
paths = ["scripts/bench-recall.py", "scripts/bench-recall.json", ".github/workflows/ci.yml"]
tags = ["bench", "search", "ci"]
subject = "recall-floor"
+++

`scripts/bench-recall.py` holds its floors to one pinned commit of this repo (`corpus` in `scripts/bench-recall.json`), read with the `ktb` under test and HEAD's `ktesio.toml`. The floors stay recall hit@1 62% and hit@5 84%, and pack hit@5 80%. HEAD's own records and files are measured too, and only reported: hits out of questions, what newer records pushed out, the room over each floor, and a warning at one question or less.

Why: dec-q290fg and dec-08m392 gated on the live records, so a set of records on any topic could move an edge question and fail a change that touched no search code. 5 of the 10 failed `ci` runs since 2026-12-02 failed on a floor alone, and each time the way out was a lower floor (88%, 86%, 84%). On a pinned commit only ktb can move the figure, so a miss is a regression. The trade dropped is that growth no longer stops a merge; the warning says it instead.

Measured 2026-12-16 at 37a6724c, hits of 58 and 44: with the model recall hit@1 36 (62%), hit@5 49 (84%), pack hit@5 37 (84%); no model 31 (53%), 41 (71%), 32 (73%). Recall sits on its floors with no room and a broken model still fails. Halving the title weight (dec-knhkz7) costs one question at hit@1 and fails.

Rules that stay:
- Room comes from better ranking (int-mga244), never from a lower floor or a pin with kinder records. Retuning to win back one question at the edge fits the 58 questions, not search.
- The pin is a commit on main, so it stays fetchable (a branch commit goes once squash-merged). It moves when a question needs a record or file the pin lacks, or a ranking change is to be held on newer records; measure with and without the model on both pins in that change, and record the move.
- The whole tree is pinned, not only `.ktesio/`: pack ranks source files, and new ones would move it as records move recall.

Tried 2026-12-08 for more room and dropped (dec-08m392; recall hit@5 with the model, 88% before): record vector text without repeated body words, 79%, since repetition carries meaning in these vectors; moving a fused hit below the rest when its vector is near one already ranked, 84% to 88% at thresholds from 0.95 to 0.6, never above. dec-knhkz7 lists the earlier knobs.

CI's checkout has depth 1, so the script fetches the pin with depth 1 into its own temporary repo, from this clone when it has the commit (offline) and else from origin. It never fetches into the checkout: depth 1 there would cut a full clone's history.

Not chosen: comparing with the base commit's figures in each run, which needs a second build of ktb.
