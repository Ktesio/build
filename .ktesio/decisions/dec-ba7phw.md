+++
id = "dec-ba7phw"
kind = "decision"
title = "Progress is derived from committed data, never stored"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/progress.rs"]
tags = ["status"]
subject = "progress"
+++

Intent state comes from its acN lines, tests citing `<intent-id>#acN` (one `git grep`) and `Ktesio-Intent:` trailers (one `git log` from the oldest intent's date). With checks: done when all are cited, doing when some are or a trailer exists. Without: done on a trailer or, for a goal, when all parts are done. Local slice state only adds a resume hint. Why: stored progress drifts and does not travel with a clone; this costs two git processes and no tokens.
