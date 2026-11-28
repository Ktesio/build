+++
id = "dec-td2j27"
kind = "decision"
title = "Progress is derived from committed data, never stored"
created = "2026-11-28"
supersedes = ["dec-ba7phw"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-model/src/scan.rs"]
tags = ["status"]
subject = "progress"
+++

Intent state comes from its acN lines, tests citing `<intent-id>#acN` and `Ktesio-Intent:` trailers (one `git log` from the oldest intent's date). With checks: done when all are cited, doing when some are or a trailer exists. Without: done on a trailer or, for a goal, when all parts are done. Local slice state only adds a resume hint. Citations come from a `git grep` of only the files changed since the last call: matches are kept per blob id from the git index in `.ktesio/cache/scan`, which never changes an answer. Why: stored progress drifts and does not travel with a clone; grep was 90% of status on a 55 MB tree (49 to 13 ms).
