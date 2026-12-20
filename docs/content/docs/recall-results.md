---
title: "Record recall across four releases"
description: "Which records fell out of the first five results, how five embedding models compared and how to repeat the checks."
weight: 81
extra:
  group: "internals"
---

On 20 December 2026 the v0.0.38 binary found the right record first for **31 of 58** questions on its release records and in the first five for **45 of 58**. Meeting the project floors here needs five more first hits and four more top-five hits. The same binary passed both floors on the pinned records. We kept the model, ranking and labels unchanged.

The [paired measurements](/recall-0.0.38.json) include the commit IDs, per-question ranks and changes to the first five results for every first or top-five gain or loss. Question numbers start at one in [the original suite](https://github.com/Ktesio/build/blob/v0.0.38/scripts/bench-recall.json). Only an active accepted ID counts. Mean reciprocal rank through ten (MRR@10) gives a first hit 1, a second hit ½ and anything beyond ten zero.

## Where the answers went

The same model and configuration ran against each snapshot. “Absent” counts questions with no active accepted record in either initial list of 22. File hits count the 44 separate pack questions.

| Records | First | First three | First five | MRR@10 | Absent | File hits at five |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| v0.0.35 (pin) | 38 | 44 | 49 | .726 | 3 | 39 |
| v0.0.36 | 34 | 43 | 46 | .668 | 5 | 36 |
| v0.0.37 | 32 | 42 | 46 | .639 | 5 | 40 |
| v0.0.38 | 31 | 39 | 45 | .616 | 6 | 39 |

Active records grew from 396 to 548. A newer record took first place on seven questions. Six answers stayed second or third. Four answers left the first five, on top of nine misses already present on the pin.

| Question | What changed between the pin and v0.0.38 |
| --- | --- |
| Q6, rolling back a wrong assumption | Text rank fell from 22 to 25, losing a vote. The answer fell from third to ninth. |
| Q43, task history in Git | Text rank went from 18 to 34 and vector rank from 7 to 15. The answer fell from fourth to 25th. |
| Q31, needing another database | The retired decision still ranked first in text search. Its replacement omitted “second database”, missed the text list and ranked 161st by vector. Q2 still found it first using technical terms. |
| Q42, past outcomes | A new digest rule mentions historical outcomes in an exclusion. The best similarity rose from .386 to .444. At .315 the answer fell outside the .12 band, losing its vector vote and dropping from first to ninth. |

Replaying releases in order preserved first and top-five totals. Q26 moved from fourth to third on v0.0.38. The two records ranked 1 and 18 in opposite lists, so their scores tied and SQLite row order broke the tie.

## What we tried

- **Close matches.** Compare distinct query words together in a heading or one of the first three sentences within 1,024 bytes. Require at least two words and a stronger match within 1% of the score, preserving independent link wins. Of the 21 misses still in the lists, only three answers beat the winner on this signal, four lost and 14 tied. First hits fell to 36 on the pin, 29 on v0.0.38 and 13 of 24 on development. Testing positions five and six separately left top-five totals unchanged.
- **Vector input.** Adding the current subject once recovered Q42 in the first five but lost first place on Q5 and Q38. The result was 29/46 on v0.0.38 and 37/48 on the pin. Admitting a raw top-22 vector outside the band with similarity above .25 and two matching heading terms yielded 30/45 and 37/49 respectively. Neither restored the six absent answers to the top five. Q9, Q17 and Q44 lack a text hit and miss the band. Q27 also misses the minimum. Q29 ranks 119th in text and 36th by vector.
- **Wording.** In two temporary copies of v0.0.38, five replacement records covered storage, a reversal, a split and an implementation refinement. One sentence per replacement explaining the current rule raised first hits from 7 to 14 and top-five hits from 13 to 16 on 16 questions. Q31 came fourth. Q2 and both cleanup probes stayed first. No retired record appeared. This supports a [manual check when replacing a record](@/docs/records.md#superseding). It changes the content and earns no credit on the frozen benchmark.

## Five static models

Each cell with two counts gives first / top-five hits. Every alternative lost pinned hits at both cutoffs. With embeddings off, the pin scored 31/41 and v0.0.38 scored 25/37. Their file hits were 34 and 35.

| Model | v0.0.35 | v0.0.36 | v0.0.37 | v0.0.38 | v0.0.38 MRR@10 | Absent | File hits at five |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| potion-base-8M | 38/49 | 34/46 | 32/46 | 31/45 | .616 | 6 | 39 |
| potion-base-4M | 33/47 | 30/44 | 27/44 | 25/44 | .564 | 7 | 39 |
| potion-base-32M | 35/48 | 30/46 | 29/44 | 29/45 | .618 | 6 | 40 |
| potion-retrieval-32M | 32/45 | 31/44 | 28/42 | 28/42 | .563 | 11 | 40 |
| blink-8M | 32/42 | 28/40 | 25/38 | 25/36 | .515 | 12 | 41 |

On v0.0.38, potion-base-32M recovered Q6 and lost Q32 at five. The retrieval model recovered Q6, Q29 and Q42 but lost six other answers at five. Blink recovered Q42 and lost ten. Switching off embeddings or changing models would also change which files and symbols workers see.

| Model | Intent probes (33) | Development (24) | Synthetic (12) | Missing symbols across 36 task packs |
| --- | ---: | ---: | ---: | ---: |
| potion-base-8M | 21/31 | 14/21 | 7/9 | 0 |
| potion-base-4M | 22/31 | 13/21 | 7/8 | 0 |
| potion-base-32M | 21/29 | 12/21 | 6/9 | 3 |
| potion-retrieval-32M | 20/29 | 12/21 | 6/7 | 6 |
| blink-8M | 21/29 | 10/22 | 7/9 | 6 |

Intent probes use release commit subjects and their intent trailers. The default found all six public development answers first. It scored 8/15 on the 18 fixture questions. With embeddings off, development scored 9/19, the synthetic suite scored 4/5 and nine packs lacked a symbol. On the original 58, crediting the [reviewed alternative](@/docs/search.md#mixed-record-evaluation) for Q8 raised the separate score to 31/46. Q44 received no extra credit.

### Cost on macOS

Five rounds rotated the order of the five models. Each run rebuilt the index, checked the loaded model, warmed up once and ran 58 CLI queries. Query CPU and elapsed times give the median and 95th percentile in milliseconds. Sync CPU and index size are medians. Peak memory is the maximum resident size during sync. Tests ran concurrently, so small timing differences are inconclusive.

| Model | Cached MiB | Sync CPU ms | Peak MiB | Index MiB | Query CPU ms | Elapsed ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| potion-base-8M | 7.56 | 1888 | 72.3 | 4.45 | 48.6 / 63.2 | 44.7 / 64.1 |
| potion-base-4M | 3.95 | 1831 | 64.6 | 4.12 | 50.0 / 72.2 | 45.6 / 90.7 |
| potion-base-32M | 31.58 | 1837 | 96.6 | 5.07 | 60.9 / 78.1 | 57.5 / 108.1 |
| potion-retrieval-32M | 31.58 | 2171 | 100.9 | 5.07 | 45.3 / 76.7 | 43.0 / 92.9 |
| blink-8M | 7.68 | 2071 | 72.3 | 4.43 | 54.2 / 70.8 | 50.9 / 79.1 |

The [measurement file](/recall-0.0.38.json) lists [MinishLab](https://huggingface.co/minishlab) revisions, licenses and SHA-256 hashes of the cached `model.kte` files. We limited the comparison to compatible static models. Transformer runtimes and changes to vector thresholds would introduce other variables.

## Repeat the comparison

Use a full clone with release tags, a release binary and cached weights. Run the [retrieval benchmark](@/docs/search.md#the-retrieval-benchmark) with the full model name and repeat with `--model off`. Keep records, configuration and binary identical across models. Compare gains and losses by question even when totals match.

No candidate cleared the earlier checks, so the final families remain unused. Collect new examples of ordinary wording for missing answers before trying another rule. Reserve the final sample for a fixed candidate that preserves earlier hits. Require gains across at least two independent families and check pack contents, stale results and cost.

For the next two releases, replay the prior and new tags in order with `python3 scripts/recall_trace.py target/release/ktb --refs OLD_TAG NEW_TAG --output /tmp/replay.jsonl`. Substitute the release tags and choose a new output file each time. Record the old and new winner for every lost question, flag repeated failures and report the margins above or below 36 first and 49 top-five hits. Revisit retrieval if either margin is one or less.
