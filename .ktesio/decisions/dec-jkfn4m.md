+++
id = "dec-jkfn4m"
kind = "decision"
title = "Reads answer from the index they have when the cache can't be written"
created = "2026-12-16"
links = ["implements:int-t3qgk5", "depends_on:dec-1jaaz6", "depends_on:dec-zy29gd"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["storage"]
+++

A full disk or a read-only checkout (a `:ro` mount, another user's checkout, a review sandbox) made `recall --text`, `pack`, `check` and `digest` exit 3, though the index to answer from was there. Those four now open the cache with `Store::open_to_read` and sync with `sync_to_read`:

- The cache opens but the sync can't write, or it only opens read-only: answer from the index as last synced, with the reason and the commit in `stale`. The sync is skipped whole. What is `gone` or packed may be behind the tree, which is why it is said in the reply and not only on stderr.
- There is no cache that can be used (none, not vetted as dec-1jaaz6 wants, an older schema, or nothing indexed yet, when "no match" would read as "nothing was decided"): index in memory for this process. That answer is current, so the reason goes in `warning`, not `stale`; run state is not in it, and no model is fetched for it.

A newer ktb's index is still refused, and a damaged one still an error. Commands that write (`sync`, `plan`, `verify`, `share`, `accept`, `reject`, and the packs `ktb run` makes) still exit 3. The MCP server never hands a stand-in to a tool that writes, as a plan kept in memory would be lost, and tries the cache again on each call.

A full disk, a read-only cache and a failed write get one message, whichever command meets them: what SQLite said, the free space (`df`), and what to do. SQLite's "unable to open database file" covers both, so ktb writes a 64 KB file beside the cache to learn which, then removes it.

Not chosen: a cache in a temp folder, which another user could plant where /tmp is shared; a second cache per user, vetted as foreign, which is one more place for run state to be lost in, to save about 2 s a call in a checkout nobody can write to; degrading on a busy cache, which already waits 10 s.
