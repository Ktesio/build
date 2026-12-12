+++
id = "dec-10nevf"
kind = "decision"
title = "Superseded records keep their place in recall's full-text list"
created = "2026-12-12"
links = ["implements:int-qfs6ja", "depends_on:dec-haw8kc"]
paths = ["crates/ktesio-context/src/lib.rs", "scripts/bench-recall.py"]
tags = ["search", "bench"]
subject = "recall-superseded-text-rank"
+++

Builds on dec-haw8kc. Recall's full-text list keeps ranking every record, superseded ones included, and drops a superseded hit only after rank fusion, as before. Ranking only live records in that list is not adopted.

Measured 2026-12-12 with `scripts/bench-recall.py` on a release build, recall hit@1 / hit@3 / hit@5 (MRR), the same on main at v0.0.34 and with this lane's earlier records:
- unchanged (kept): 67% / 78% / 84% (0.741)
- live records only, filtered in SQL before the list's limit, so it still holds k*2 live hits: 66% / 78% / 84% (0.730)
- one alternate, a superseded hit's place given to its live head: 62% / 78% / 84% (0.712)
Pack hit@5 stays 82% in all three. With no model the live-only list ranks the same (53% / 67% / 71%), since with one list dropping a superseded hit before or after fusion keeps the order; the live-head alternate drops to MRR 0.595 from 0.602.

Live-only moves dec-06c2yb up into fifth place and pushes dec-0ncvrj out of it, so hit@5 stays 49 of 58, and one first place becomes second. It meets the gates on the letter (49 of 58, hit@1 at or above 62%, no drop without a model) but buys no hit@5 margin, its only reason, and costs a hit@1 answer. When a superseded hit leaves the list, every live hit below it moves up a place, the answer's rivals as much as the answer.

It differs from the earlier compact try (hit@1 66% to 64%): that one dropped superseded hits after the limit, so the list held fewer live hits; this one keeps the list full. No benchmark question expects only a superseded record: the four that accept dec-ygf6h9 or dec-k9jye2 also accept the record that replaced it.

Next levers for margin: a fixed candidate depth for each list in place of k*2, which also stops superseded hits from filling a small page's full-text list (with no model, limit 1 and four superseded hits on top return nothing: the list holds 2 x (limit + skip + 1) hits), then the column weights of dec-knhkz7.

Decided by Islam on 2026-12-12: run the ranking experiment now, first in its lane, and keep it only if the gates pass.
