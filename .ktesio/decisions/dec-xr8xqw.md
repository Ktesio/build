+++
id = "dec-xr8xqw"
kind = "decision"
title = "potion-base-8M stays the default embedding model; blink-8m measured, mixed results"
created = "2026-11-28"
supersedes = ["dec-2eq2a8"]
paths = ["crates/ktesio-embed", "scripts/bench-recall.py"]
tags = ["embeddings"]
subject = "embedding-model"
+++

Keep potion-base-8M: it finds decision records first more often, and blink-8m's edge on code is small.

Measured 2026-11-28 with scripts/bench-recall.py on this repo: 58 record questions and 44 code tasks, paraphrased, with known answers. 29 + 18 of them were written as a second set after the first results and before any tuning. Full recall/pack pipeline, hit@1 / hit@5:
- potion-base-8M: records 79% / 95%, code 57% / 86%
- blink-8m: records 60% / 88%, code 59% / 86%
- no model: records 60% / 81%, code 55% / 77%
The records gap at hit@1 (79% vs 60%, 11 of 58 questions) is the one large difference. On the second set alone it is 86% vs 62% (n=29). On code blink is slightly ahead (hit@1 59% vs 57%, hit@3 84% vs 77%). Speed is the same: 256 dims, about 30k tokens. The sets are small, so a few points either way is noise. blink-8m's higher MTEB average (55.35 vs 51.08, https://github.com/MinishLab/model2vec/blob/main/results/README.md) does not carry over to these records.

This is not a loader bug: our embeddings match the model2vec library (median cosine 1.000; the lowest, 0.93, comes from our intended camelCase splitting). Tried for blink and dropped: zipf, IDF and norm-power token weights (all worse), and title-only or per-sentence record vectors (best: second-set hit@1 69%, still under potion, at several vectors per record). blink weights common words relatively more (stopword-to-content norm ratio 2.7x against potion's 5.3x). That fits its weaker results on prose records and question-style queries, but it does not prove the cause.

Revisit with `bench-recall.py --model <spec>` when a new static model ships.
