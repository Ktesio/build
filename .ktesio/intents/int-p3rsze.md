+++
id = "int-p3rsze"
kind = "intent"
title = "A bad embedding model is an error, never a crash or a deleted file"
created = "2026-12-12"
paths = ["crates/ktesio-embed"]
tags = ["embeddings", "security"]
+++

The embedding model named by `[index] model` comes from the network or from a folder on disk, and ktb reads it in every sync and in the MCP server. A broken or hostile model file must cost an error and a sync without embeddings, never a crash, an unbounded download or a deleted file.
ac1: the model download uses https only (file for local mirrors), on redirects too, with a size cap and a time limit, as `ktb update` does; a model file over the cap is refused before it is read.
ac2: converting a model2vec folder with a shape, header or vocabulary that does not fit its data returns an error and does not panic.
ac3: loading a truncated or corrupted `model.kte`, including one with out-of-range counts or row mapping, returns an error and does not panic, and a model that loads embeds any text without panicking.
ac4: a model given as a local folder is converted next to its files and none of them is deleted; only the files ktb downloaded into its own model cache are removed after converting.
