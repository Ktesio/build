+++
id = "int-c7c2tr"
kind = "intent"
title = "Explain record retrieval losses and catch live regressions on retrieval changes"
created = "2026-12-20"
+++

Maintainers need to distinguish movement caused by a larger corpus from a regression in the binary.
Out of scope: changing ranking, accepted answers or the pinned CI floors.
ac1: Test-only traces explain both lists and the fused order including the effect of links, ties and pagination.
ac2: A paired decline in first or top-five hits fails a retrieval change while an unrelated change remains report-only.
ac3: Replay checks clean and incremental indexes against CLI output and reports query-level gains, losses and omissions.
