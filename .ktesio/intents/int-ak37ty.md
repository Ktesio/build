+++
id = "int-ak37ty"
kind = "intent"
title = "Distinguish unavailable retrieval targets and model fallback from ranking changes"
created = "2026-12-19"
paths = ["scripts/bench-recall.py", "crates/ktesio-cli/tests/recall_measurement.rs"]
+++

The benchmark needs reachable answers and an active model in both checkouts.
Out of scope: changing ranking, questions, the pin or the floors.

ac1: Fail a pinned question with only missing or superseded answers, accept a valid alternative and explicitly report unavailable live targets as dataset drift.
ac2: Check both trees for the requested model. Fail unintended fallback or mismatch and preserve deliberate off. Cover missing, superseded, alternative, default and custom cases offline.
