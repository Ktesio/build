+++
id = "dec-v8wsv0"
kind = "decision"
title = "Compare binaries on the same records for retrieval PRs"
created = "2026-12-20"
links = ["implements:int-c7c2tr", "depends_on:dec-6stnxt"]
paths = ["scripts/recall_pair.py", "scripts/recall_trace.py"]
tags = ["search"]
subject = "live-recall-comparison"
+++

Keep the pinned gates for every PR. Test retrieval changes for net losses at one and five on the same proposed records with the same questions and configuration. Comparing different corpora would blame ranking code for unrelated new records. Continue reporting live drift on other changes. Inspect candidates only in a test harness to leave shipped responses, runtime costs and schema budgets unchanged.
