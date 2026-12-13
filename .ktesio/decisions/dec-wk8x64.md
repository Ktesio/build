+++
id = "dec-wk8x64"
kind = "decision"
title = "A model change resets every vector"
created = "2026-12-13"
links = ["depends_on:dec-0ncvrj", "implements:int-gr9eha"]
paths = ["crates/ktesio-index/src/sync.rs", "crates/ktesio-embed/src/lib.rs"]
tags = ["index"]
subject = "embed-model-switch"
+++

Builds on dec-0ncvrj. Vector keys are salted with the model id, but a sync embeds only rows that have no key, so after a switch of `[index] model` (or a new `model.kte`) every unchanged symbol, module and record kept the old model's vector. Those score 0 against the new model's query (another size) or meaningless (the same size), so recall fell to its no-model ranking without a word.

The cache's `meta` keeps `embed_model`, the id of the model the vectors were made with. A sync that loads a model with another id clears every key in the same transaction (`UPDATE syms/files/recs SET eh=NULL`), embeds everything again and writes the new id; the generation bump clears cached packs. With the model off nothing is reset, so the same model turned back on reuses its vectors. A first sync by a build that predates the key resets once, and finds its vectors cached, so nothing is embedded again.

`meta` also keeps `embed_file`, the identity of the model file read (device, inode, mtime and length on unix; mtime and length elsewhere), taken from the open file so it names what was mapped. A model file is replaced by rename, never in place, so a sync can later skip loading the model when the identity is unchanged.

Not chosen: a schema bump, which would rebuild the whole index for every user; skipping vectors at query time when the ids differ, which costs a read per query and still leaves them stale.
