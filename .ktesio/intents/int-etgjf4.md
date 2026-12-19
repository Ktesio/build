+++
id = "int-etgjf4"
kind = "intent"
title = "Measure the effect of sharing setup in six verification test targets"
created = "2026-12-19"
paths = ["crates/ktesio-cli/tests/verify_docs_follow_up_lenses.rs", "crates/ktesio-cli/tests/verify_free_text_trailers.rs"]
+++

Pilot a shared isolated Git fixture in one family of verification tests. Preserve separate integration targets and behavior. Stop expansion if the measured cost increases.

ac1: Keep test targets, counts, assertions, distinct environments, HOME, Git identity, cleanup and scenario-specific settings. Exercise every target independently and together.
ac2: Measure fixture lines, compiled bytes, repeated compile CPU and flakiness before and after. Keep the pilot narrow and report regressions. Aim for 25% fewer setup lines.
