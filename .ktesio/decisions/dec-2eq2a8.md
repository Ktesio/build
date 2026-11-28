+++
id = "dec-2eq2a8"
kind = "decision"
title = "potion-base-8M stays the default embedding model; blink-8m measured and not adopted"
created = "2026-11-28"
paths = ["crates/ktesio-embed", "scripts/bench-recall.py"]
tags = ["embeddings"]
subject = "embedding-model"
+++

blink-8m scores higher on MTEB but loses on this repo's records, so potion-base-8M stays the default.

Measured 2026-11-28 with scripts/bench-recall.py (58 paraphrased record questions, 44 code-search tasks, known answers; 29+18 of them written as a held-out set after the first run). Full recall/pack pipeline, hit@1 / hit@5:
- potion-base-8M: records 79% / 95%, code 57% / 86%
- blink-8m: records 60% / 90%, code 59% / 89%
- no model: records 62% / 81%, code 55% / 77%
On the held-out records alone potion has hit@1 86% against blink's 62%. Speed is the same (256 dims, about 30k-token vocab).

Our embeddings match the model2vec reference library (median cosine 1.000; the lowest 0.93 comes from our intended camelCase splitting), so this is not a loader bug. Tried for blink: zipf, IDF and norm-power token weights (all worse), and record views of title only, max(title, title+body) and per-sentence max (best per-sentence: held-out hit@1 69%, still under potion, and several vectors per record). blink down-weights common words less (stopword/content norm ratio 2.7x against potion's 5.3x), which fits its weaker results on prose-heavy records and question-style queries.

Revisit when a new static model comes out: run bench-recall.py with --model and compare.
