+++
id = "dec-9ngse9"
kind = "decision"
title = "Freeze topic families and review complete alternatives separately"
created = "2026-12-20"
links = ["implements:int-yt811w", "depends_on:dec-ve7aw6"]
paths = ["scripts/recall_eval.py"]
tags = ["bench"]
subject = "mixed-recall-evaluation"
+++

Freeze the 48 answerable questions and eight obsolete premises before testing alternatives. Keep each family on one side of the split. Report public issue paraphrases against the release where their targets are active. Use separate synthetic repositories for missing kinds and negative cases. Review development cases only until the final candidate is fixed. A revealed set becomes a regression check.
For the original 58, preserve every primary label. In the separate useful-answer comparison, human review accepted the no-change check exception for Q8 and rejected the incidental installation mention for Q44. Unreviewed alternatives receive no credit. Never gate on the auxiliary result.
