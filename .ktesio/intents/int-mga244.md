+++
id = "int-mga244"
kind = "intent"
title = "Recall has room above its benchmark floors"
created = "2026-12-10"
paths = ["crates/ktesio-context/src/lib.rs"]
tags = ["search"]
+++

Recall hit@1 on this repo's own questions stood at 62%, the floor itself, after the 0.0.29 batch, so the next pull request that adds records would fail `scripts/bench-recall.py`. Each feature adds a cluster of records that competes with the one a question expects. Recall needs room that comes from ranking better, not from a lower floor.
Out of scope: changing the floors, the model, record vectors or the text query.
ac1: `recall` embeds the query's content words, its words through the same filter as the bm25 query (no question words, no stop words), and the whole question when none are left
ac2: `scripts/bench-recall.py` measures recall hit@1 at least 2 questions above the 62% floor with the default model, with hit@5 at or above its 86% floor and pack hit@5 unchanged
