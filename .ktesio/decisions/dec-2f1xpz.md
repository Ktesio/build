+++
id = "dec-2f1xpz"
kind = "decision"
title = "Check retrieval targets in each synced index and require the requested model"
created = "2026-12-19"
links = ["implements:int-ak37ty", "depends_on:dec-6stnxt", "depends_on:dec-10nevf"]
paths = ["scripts/bench-recall.py", "crates/ktesio-cli/tests/recall_measurement.rs", "docs/content/docs/search.md"]
tags = ["bench", "search", "embeddings"]
+++

scripts/bench-recall.py checks each question against the active record ids or indexed files in that clone after sync. Superseded records stay on disk but cannot win a text search. Any listed active id answers the question. An unlisted successor does not. Fail an unanswered question on the pin. On HEAD report dataset drift with the question and reasons and omit just those rows from live scores. The pin and its floors stay independent of HEAD.

Check each sync reply against the requested model before scoring either tree. A model that failed to load would silently measure full-text search alone, even for an explicit comparison. Only --model off accepts the deliberate configuration-off reply. Preserve the actual reply in errors so a failed load and a different model can be told apart.
