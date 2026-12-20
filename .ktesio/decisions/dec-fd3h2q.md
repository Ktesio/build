+++
id = "dec-fd3h2q"
kind = "decision"
title = "Confirm only named decisions against one complete review group"
created = "2026-12-20"
links = ["implements:int-42d8wr"]
paths = ["crates/ktesio-verify/src/confirm.rs", "crates/ktesio-cli/src/main.rs"]
subject = "explicit-stale-review"
+++

Keep the ordinary first-path summary, individual findings and single-ID command. For opt-in review use the full historical check. Group stale decisions by every changed path, binding their current contents and the decision records to a digest. Validate the entire explicit selection before writing the reviewed blobs to the existing per-ID files. Re-reading each file during the write could confirm a later edit. The note and digest are required for batches. There is no confirm-all or new MCP permission.
