+++
id = "dec-4n7ha2"
kind = "decision"
title = "Free-text verify leaves empty trailers and the review line out"
created = "2026-12-11"
links = ["implements:int-p040h9", "depends_on:dec-w5n390"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

Free-text verify has no task or slice, so its commit leaves those trailers out instead of writing them empty, and it gets no `Ktesio-Review`: outside a slice no review is planned and `status` reads lenses only beside a slice, so the line could only read as a review that happened. A slice's commits keep `Ktesio-Review` as dec-w5n390 says; it names lenses to review with. A free-text commit of records alone names one intent in `Ktesio-Intent` when every record is it or links to it, the intent has checks and a version of it was committed before: `status` then reads the intent as started, never built, since a commit builds only an intent without checks; like any commit that carries it, it fires a `committed` move and `next` resumes it. `digest` lists commits by `Ktesio-Task`, so free-text ones no longer show there.
Not chosen: renaming the trailer to `Ktesio-Review-Asked` (older branches and builds read `Ktesio-Review`), naming a new or check-less intent, a placeholder task id to keep digest listing free text.
Why: bookkeeping commits read as reviewed and named no intent (#270).
