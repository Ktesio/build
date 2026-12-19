+++
id = "dec-7sdy2a"
kind = "decision"
title = "Separate file hits, retained instructions and the cost of correct work"
created = "2026-12-19"
links = ["depends_on:dec-57ym34", "implements:int-wrzz1y"]
paths = ["scripts/bench-recall.py", "scripts/bench-holdout.py", "scripts/bench-context.py"]
tags = ["bench"]
subject = "retrieval-evidence-037"
+++

Keep the pinned gates, current budgets and default model. In an offline 0.0.37 replay an 8700 balanced ceiling kept 33 of 44 file hits and cut the median estimate from 11989.5 to 8688, but 41 packs lost record references and none of six small task inputs shrank. A forced lexical file seed reduced pinned hits from 37 to 32. Reranking ten records by title and lead overlap reduced first-place pinned results from 36 to 32. Do not ship these variants.

Use before-change snapshots and independent pressured tasks to check the actual evidence delivered. A usage estimate cannot demonstrate billed savings. Require complete accounting across all attempts, unchanged task correctness, no safety losses and lower cost per success or fewer interventions before revisiting defaults. Keep the approved aggregate cap and the stop on uncertain accounting.
