+++
id = "dec-haw8kc"
kind = "decision"
title = "Recall embeds the query's content words, not the whole question"
created = "2026-12-10"
links = ["depends_on:dec-knhkz7", "implements:int-mga244"]
paths = ["crates/ktesio-context/src/lib.rs"]
tags = ["search"]
subject = "recall-query"
+++

Builds on dec-knhkz7. `recall` (and a pack's records) embeds the query's content words for its vector list: the words its text query ranks on, without question words (how, what, why, who, which, where, does) or stop words, and the whole text when none are left. The model is a static embedding whose vector is a mean over tokens, so "is", "the" and "how" pulled every question's vector towards records that are about none of them.

Measured 2026-12-10 with `scripts/bench-recall.py` on main at v0.0.29, recall hit@1 / hit@3 / hit@5 (MRR):
- whole text (before): 62% / 74% / 86% (0.712)
- without question words only: 64% / 78% / 84% (0.723)
- content words (chosen): 67% / 81% / 86% (0.746)
Pack hit@5 stays 86%, and with no model nothing changes (52% / 71%).

Tried and dropped the same day: a porter stemmer on the record text index (60% / 78% / 86%, and 60% / 81% / 86% with content words); the mean of the whole and question-free vectors (64% / 74% / 84%); a convex blend of normalized bm25 and cosine in place of rank fusion (55-57% hit@1, and three to six times slower); vector bands of 0.08, 0.2 and none (57-59% hit@1).
