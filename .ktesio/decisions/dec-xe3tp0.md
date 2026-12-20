+++
id = "dec-xe3tp0"
kind = "decision"
title = "Use independent links to resolve close hybrid record matches"
created = "2026-12-19"
links = ["implements:int-d5tzpn"]
paths = ["crates/ktesio-context/src/lib.rs"]
tags = ["search"]
subject = "recall-link-agreement"
+++

When the first two active results of a hybrid query differ in reciprocal rank score by at most one percent of the second score, prefer the second only if two distinct active hits link to it and the first lacks that support. Count each source once. Ignore self-links. Use the fixed first window so paging never changes this order. Leave direct ID reads, text-only results, scores outside the first two and tier limits alone. Invalidate cached packs when the order changes.

On 58 questions the compiled rule raised first hits from 36 to 38 on the pin, from 32 to 34 on 0.0.36 and from 30 to 32 on 0.0.37. The top five stayed at 49, 46 and 46. On 33 release subjects queried for their intent trailers it retained 21 first and 31 top-five hits. Boosting decisions by kind would favor every accepted answer in the question set and could obscure goals. Changes to fusion depth or BM25 weights also lost existing hits. Use agreement only to resolve close calls.
