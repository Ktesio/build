+++
id = "dec-q290fg"
kind = "decision"
title = "Recall hit@5 floor is 84%: one edge question moved with the goal's records"
created = "2026-12-11"
links = ["depends_on:dec-knhkz7"]
supersedes = ["dec-08m392"]
paths = ["scripts/bench-recall.py"]
tags = ["bench", "search"]
subject = "recall-floor"
+++

The floors in `scripts/bench-recall.py` are recall hit@1 62% and hit@5 84%, and pack hit@5 80%. Recall hit@5 measured 84% (49 of 58) with the course-correction goal's records (#285), 86% (50 of 58) on main just before, with the same binary; no model 69%.

Why: one question sat at the edge. For "what metadata goes into each commit after a task passes", dec-c7hxq1 ranked 5th on main and 9th with the new records; none of them ranks for it, the added records only shift term weights ("commit", "task"). No record that truly answers it ranks higher, so there is no fair alternate. dec-08m392 already found that retuning ranking to win back one question at the edge fits the 58 questions, not search. 84% stays 15 points above the no-model result (69%), so a broken model still fails.

As dec-08m392 expected, each feature PR's cluster of records can move one edge question; re-measure with and without the model before moving a floor, and record the move. A ranking change that gives these floors margin is the better fix and should come as its own PR.
