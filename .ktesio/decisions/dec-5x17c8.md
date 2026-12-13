+++
id = "dec-5x17c8"
kind = "decision"
title = "One ktb at a time fetches a hub model, under an OS lock"
created = "2026-12-13"
links = ["implements:int-gr9eha", "depends_on:dec-5t0f34", "depends_on:dec-wxpr8d"]
paths = ["crates/ktesio-embed/src/convert.rs", "crates/ktesio-embed/src/lib.rs"]
tags = ["embeddings"]
+++

Hardens dec-8n0gyv and dec-5t0f34; supersedes nothing. Two sessions that started at once both fetched the model into the same cache folder: they wrote the same `<file>.part` names over each other, the one whose rename failed removed the whole folder, and the other's fetch then failed in it, so neither got a model.

Everything that writes or removes a hub model's cache folder (fetch, converting leftover downloads, removing a model that does not load) now runs under an OS lock (`File::try_lock`, as dec-wxpr8d chose for the moves lock) on `.locks/<folder>` beside the folder. A waiter polls every 50 ms for as long as its caller allows: 31 minutes for fetch and open (one file's three 600 s tries and a minute), less for a caller with a shorter fetch budget, such as an implicit sync. Once it holds the lock it looks again: a `model.kte` that loads is used, not fetched again. A model that already loads takes no lock. Each file downloads to `<file>.part.<pid>` and a failed one removes only its own; under the lock, temp files with another pid are a killed fetch's and are removed. The folder is removed only under the lock, and never while its `model.kte` loads.

Not chosen: the planned create-new `fetch.lock` inside the folder, judged stale after about 31 minutes. A killed fetch would block the next one for that long, a clock change could make it never stale, and removing the folder would remove the lock with it. The OS lets go of the lock when its holder exits; the lock file stays, outside the folder, so removing a broken model never removes a lock. A hub folder never starts with `.`, so no model is named `.locks`.
