+++
id = "int-qxpeya"
kind = "intent"
title = "Reconcile historical acceptance criteria with their original releases and audit the three open assumptions"
created = "2026-12-19"
paths = ["docs/content/docs/records.md", "docs/content/docs/cli.md"]
+++

Four historical intents have seven unmatched criteria. Use dated records and verifiable tests rather than today's moving benchmarks. Leave every unproven check and updater verification open.

ac1: For each of the seven criteria record its dated requirement, commit, evidence and verdict. Cite proven results in the corresponding executable audit and leave gaps explicit. Keep the parent and dedicated updater requirement untouched.
ac2: Test that the three built_on descriptions distinguish commits from path_only. Verify historical docs and performance against original sources. Confirm results in a clean clone.
ac3: Check the cache key, CLI-based pivot and Git optional locks assumptions with focused tests against current implementation before settling only confirmed assumptions.
