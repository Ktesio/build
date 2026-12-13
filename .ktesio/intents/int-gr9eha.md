+++
id = "int-gr9eha"
kind = "intent"
title = "Index sync correctness and no-op speed, model safety"
created = "2026-12-13"
paths = ["crates/ktesio-index/src", "crates/ktesio-store/src", "crates/ktesio-embed/src"]
tags = ["index"]
+++

One lane intent for all A items: the index sync bumps its generation inside its own transaction, deletes a changed file's symbols by the id the upsert returns, re-hashes files whose mtime is racy, re-embeds when the model changes, names a damaged cache, serializes model fetches, skips the write lock, record load and model load when nothing changed, and bounds model fetches for implicit syncs while init fetches the model. For anyone who packs, recalls or plans against an index that a crash, a concurrent ktb, a quick edit or a model switch could leave stale. One acceptance check per item.

Out of scope: automatic move-aside or salvage of a damaged index.db (doctor and a clear error only, decided).

ac1: the sync bumps the index generation and clears the pack cache in the same transaction as its data writes, so a sync that fails after its writes leaves the next pack not served from the cache.
ac2: a changed file's old symbols are deleted by the file id the upsert returns, so two syncs interleaved on one repo leave exactly one row per symbol.
ac3: a file rewritten with the same size inside the racy-mtime window is re-hashed, and its new symbol is found.
ac4: switching the embedding model re-embeds every symbol, module and record, and the vector table holds only the new model's keys.
ac5: a damaged `.ktesio/cache/index.db` makes doctor report the index as not OK, and every sync-based command fails with an error that names the file and the remedy.
ac6: two processes fetching the model at once both end with a loading model, and neither removes the other's download.
ac7: a sync with nothing to do takes no write lock, loads no records and no model, and writes nothing.
ac8: an implicit sync gives up fetching the model after a short limit (no retry, 3 s connect), while `ktb init` and an explicit sync fetch it with the full limits.
