+++
id = "dec-8n0gyv"
kind = "decision"
title = "Static model2vec embeddings computed in the binary, not fastembed"
created = "2026-11-26"
paths = ["crates/ktesio-embed"]
subject = "embeddings"
+++

The plan named fastembed-rs. It needs the ONNX runtime, a tokenizer crate and tens of MB of native code, and costs milliseconds per sentence. ktesio-embed reads model2vec static embeddings instead: a WordPiece or unigram greedy tokenizer, mean pooling and L2 normalization, a few microseconds per sentence with no runtime. Default model minishlab/potion-base-8M (256 dims), converted once into model.kte (i8 rows plus per-row scales, about a quarter of the original) under the user cache folder and shared by every repo. Fetched with the system curl, so no HTTP stack ships in the binary; fetch is retried at most once an hour. [index] model = "off" or a local folder for offline machines. With no model, search falls back to FTS5 plus graph walks and doctor says so.
