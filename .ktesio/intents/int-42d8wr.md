+++
id = "int-42d8wr"
kind = "intent"
title = "Review shared changes once and confirm selected stale decisions"
created = "2026-12-20"
paths = ["crates/ktesio-verify/src/confirm.rs"]
+++

Review shared changes once and confirm selected stale decisions (#412).
ac1: Group stale decisions by their complete changed paths and contents, with IDs, titles and a review digest.
ac2: Require a shared note, an explicit subset and a matching digest. Reject changed content, paths or membership before writing.
ac3: Keep a separate confirmation per selected ID and restore warnings on later edits. Preserve ordinary checks and single-record confirmation.
