+++
id = "dec-ba7phw"
kind = "decision"
title = "What's left is derived from committed data, never stored"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/progress.rs"]
tags = ["status"]
subject = "progress"
+++

An intent's state comes from its acN lines, tests anywhere in the tracked tree that cite `<intent-id>#acN` (one `git grep`), and `Ktesio-Intent:` trailers (one `git log` bounded by the oldest active intent's date). With checks: done when every check is cited, doing when any is cited or a commit carries the intent, else todo. Without checks: done once a commit carries it, or when it has intent dependencies and they are all done. Local run state only adds a resume hint (the newest open slice with planned tasks). Why: a stored status drifts and does not travel with a clone; this costs two git processes and no tokens.
