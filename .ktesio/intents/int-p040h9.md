+++
id = "int-p040h9"
kind = "intent"
title = "Free-text verify writes only the trailers it can fill"
created = "2026-12-11"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

Issue #270: a free-text `verify "TEXT" --commit` outside any slice wrote `Ktesio-Task:` and `Ktesio-Slice:` with nothing after them, and a `Ktesio-Review:` naming lenses before any review, and a records-only commit about one intent did not name it.

ac1: a free-text commit carries no `Ktesio-Task`, `Ktesio-Slice` or `Ktesio-Review` line; the reply still gives `review`, and a planned task's commit keeps all three.
ac2: a free-text commit of records alone names their intent in `Ktesio-Intent` (its live id) when every record is that intent or links to it, the intent has checks, and a version of it is already committed.
ac3: records about two intents, a new intent, an intent with no checks, or a record that links none leave `Ktesio-Intent` out.
