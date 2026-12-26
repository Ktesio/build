---
title: "Storage and search"
description: "Internals: the tables in index.db, what gets a vector, the search pipeline, and the measurements behind SQLite and the embedding model."
weight: 80
extra:
  group: "internals"
---

Ktesio Build keeps records in Git and indexes them locally. Search combines SQLite full-text results with a vector scan. It needs no server. This page says how each part works and what was measured before choosing it. Read it when you change indexing, search or the model. To use packs and search, [Context packs](@/docs/context.md) is enough.

## Where data lives

Git is the source of truth. [Records](@/docs/records.md) are Markdown files with TOML front matter under `.ktesio/`, one folder per kind. They are reviewed in PRs, shared with the repo and readable without `ktb`.

`.ktesio/cache/index.db` is one SQLite file. It is git-ignored and holds two kinds of tables (`dec-c01ssz`).

Index tables are rebuilt from git, and dropped when the cache holds an older schema than the running `ktb`'s. Open checks, and so does every sync, so a `ktb` that has the cache open sees what another version did meanwhile. An index with a newer schema is left alone ([below](#two-versions-on-one-cache)):

| Table | Holds |
| --- | --- |
| `files` | path, hash, language, doc summary, imports |
| `syms` | name, kind, signature, line, exported, doc |
| `edges` | module edges |
| `recs` | copies of the records |
| `sym_fts`, `rec_fts` | FTS5 full-text indexes |
| `emb` | vectors |
| `packs` | cached packs |

Run state is never dropped, only added to:

- `slices`, `tasks`
- `outcomes`, which routing learns from
- `triaged` (`triage` holds what earlier builds stored by kind), `team`, `asm_uses`, `verify_cache`, `meta`

Between checkpoints the changes sit in `index.db-wal`, which is cut back to 4 MB after a larger write.

The MCP server keeps its connection open between calls. Before each call it checks that the file at `.ktesio/cache/index.db` is still the one it opened (the same device and inode). If the file was deleted (`rm -rf .ktesio/cache`, `git clean -fdx`), replaced, or turned into a symlink, the server opens the cache again. Otherwise SQLite would keep writing run state into the deleted file, where no other `ktb` sees it.

A cache file is someone else's when it came with a clone. Every connection runs with SQLite's defensive flag on, `trusted_schema` off and `cell_size_check` on. `.ktesio/cache/index.db.vetted` holds the device and inode the file had when this machine made or vetted it; a file that does not match is checked once with `git ls-files`. One git tracks is moved to `index.db.from-git` and a new cache starts, with a line on stderr saying to run `git rm -r --cached .ktesio/cache`. With no git checkout to ask, a file this machine did not make goes to `index.db.unvetted` instead, as does a cache file that is a symlink. The line says how to take the run state in it back. In a checkout where git gives no answer (it hangs, is missing or refuses the folder) nothing is moved: the command exits 3 with git's error, and the cache is used once git answers (`dec-1jaaz6`). A `.ktesio` or `.ktesio/cache` that is a symlink stops the command with a message. Until a command that writes moves such a file, `status` reads none of its run state: no open slices, no cap question and no unfinished tasks (`dec-1jaaz6`).

When a worktree opens `.ktesio/cache/index.db` for the first time, it discovers sibling worktrees from `.git` metadata and seeds index tables and vectors from the most recently active vetted, same-schema sibling via SQLite `VACUUM INTO`, clearing all sibling run-state tables before atomically renaming and vetting the file (`dec-et9pqk`). It also copies the sibling's blob-keyed scan cache if absent. Normal `sync` then re-checks the seeded index against the new worktree's files.

A damaged cache file is reported, never repaired (`dec-q1k2qb`). When SQLite says `index.db` is not a database or is malformed, any command that writes or reads the index or run state (`sync`, `pack`, `plan`, `verify`, `run` and the rest) exits 3 with an error that names the file and the remedy, and the `index` row of `ktb doctor` says `no`. `status` reads the cache read-only; when it can't (a damaged file, a lock that outlasts 5 s), it says why in `run_state` instead of reporting no open slice. The remedy: stop ktb (end the host session that runs `ktb mcp`, which would keep writing to the moved file), then, from the repo root, move the file and its `-wal` and `-shm` into a new folder and rebuild the index:

```sh
(cd .ktesio/cache && d=damaged-$(date +%Y%m%d%H%M%S) && mkdir $d && for f in index.db index.db-wal index.db-shm; do [ ! -e $f ] || mv $f $d/ || exit 1; done) && ktb sync
```

The three files keep their names in the new folder, so SQLite pairs them again and commits still in the write-ahead log stay with the moved file. Don't delete `.ktesio/cache/` or move `index.db` alone: the run state in it can't be rebuilt. A busy or locked cache is not damage and keeps its own message.

### When the cache can't be written

A full disk, a read-only checkout or a failed write doesn't stop the commands that only read (`dec-jkfn4m`). `recall --text`, `pack`, `check` and `digest` skip the sync, answer from the index as last synced and exit 0; the reply's `stale` says why and at which commit. With no index to read (no cache yet, one from a clone, or one of an older schema), they build one in memory for the call, without run state or a model fetch. That answer is current, so the reason is in `warning` instead. Nothing is written to a temp folder. `digest` does not move its mark then.

`sync`, `plan`, `verify`, `run`, `share`, `accept` and `reject` need to write, so they exit 3. The error, like `stale`, names the cause, the free space and what to do: free some space, or make the folder writable. `status` reads the run state from a read-only cache too.

### Two versions on one cache

The index only moves forward (`dec-63s3da`). When a newer `ktb` made the index with a schema this one does not know, `sync`, `pack`, `plan`, `check`, `digest`, `import` and `recall --text` exit 3 with an error that names both versions, and write nothing. `status`, `recall <id>` and the run state still work, and so does `verify`: its commit lands, with that error in `index_error`. The ways out:

- `ktb update`, then restart sessions whose `ktb mcp` is older.
- To stay on the older `ktb`, its `ktb sync --full`. It rebuilds the index for that version and keeps the run state. The newer `ktb` rebuilds it again when it next syncs, so use one version per checkout.

`meta` names the newest `ktb` that wrote the index. The name moves forward with a sync that has something to write; only `sync --full` moves it back.

## What gets a vector

`ktb sync` embeds three things:

| Source | Text embedded |
| --- | --- |
| Exported symbol | name split into words, kind, signature, doc, file stem |
| File | one summary: path words, doc, up to 24 exported names |
| Active record | title twice, then the first 600 characters of the body without its `acN` checks |

A vector has 256 dimensions, stored as `i8` with a 4-byte scale: 260 bytes each. Its key is a hash of the embedded text, salted with the model id. Unchanged text is never embedded again. A different model (another `model` setting, or a new `model.kte2`) gets different keys, and the next sync embeds every symbol, file and record again, because the old model's vectors can't be compared with the new one's. The id hashes the model file's first MiB, so a replaced file is also checked by a hash of all of it, and a model that shares the id gets no vector from the cache. With embeddings off nothing is reset, so the same model turned back on reuses its vectors. Vectors that nothing refers to are dropped at the end of each sync below 50,000 files, and amortized from 50,000 files up (swept when churn reaches 10% of `emb`, on `sync --full`, or on a model change; `dec-y33nsy`).

After sync, `.ktesio/cache/vectors.slab` holds a memory-mapped copy of the vectors sorted by hash. Search can scan it directly. If the file is absent, corrupt or from another index generation, search reads the vectors from SQLite instead.

Sync does the embedding. At query time only the query itself is embedded.

## The model

Ktesio Build computes static [model2vec](https://github.com/MinishLab/model2vec) embeddings inside the binary (`dec-8n0gyv`):

- a greedy WordPiece or unigram tokenizer;
- camelCase and snake_case identifiers split into words;
- mean pooling, then L2 normalisation.

New conversions write the KTE2 format. The loader searches a sorted vocabulary in the memory-mapped model file without copying every word into a hash table. If `model.kte2` is absent, the loader can still read a KTE1 model from `model.kte`.

One sentence takes a few microseconds. There is no ONNX runtime.

The default model is `minishlab/potion-base-8M`. After the one fetch per machine, it is converted to `model.kte2`, which stores `i8` rows and is about a quarter of the original size. A failed fetch is retried at most once an hour by the sync other commands run first, with short limits; `ktb sync` tries every time. A sync loads the model only when it has something to embed, and the MCP server keeps it loaded between calls while the model file stays the same.

[Context packs](@/docs/context.md#embeddings) says where the model is kept, how to pick another one and how to turn embeddings off.

## How search runs

Search lives in `crates/ktesio-context`. Every query takes the same steps:

1. **Full text.** FTS5 ranks symbol or record words by BM25. Stop words are dropped and the remaining terms are OR-ed. For records, question words (how, what, why, who, which, where, does) are dropped too, and a word in a record's title, id or subject counts eight times one in its body.
2. **Vector scan**, if a model is loaded. A brute-force integer dot product runs over the stored `i8` vectors and keeps the top k. A hit is dropped when its cosine is 0.25 or less, or when it is more than a band below the best hit.
3. **Merge.** The ranked lists are merged by reciprocal-rank fusion. A record search fuses the top 22 hits of each list, whatever page was asked for, so `--limit 3` returns the top of the default page of 10 and the pages of one search never overlap. A page that reaches past what those lists hold continues, after them, in the order of a deeper fusion.

| Searched | Band below the best hit |
| --- | --- |
| records | 0.12 |
| symbols | 0.25 |
| files | 0.2 |

The two commands use the pipeline differently:

- `ktb recall --text` searches records. When both text and vector results contribute and the first two scores differ by at most 1% of the second, links can break the tie. The second moves up only if two distinct active matches link to it and the first lacks that support. Self-links and repeated links from the same record add no votes. Only the first two can trade places.
- `ktb pack` searches symbols and file summaries. It then adds the module neighbours of the hit files (a graph walk) and the records whose `paths` cover them, and cuts the result to the tier budget. See [What a pack contains](@/docs/context.md#what-a-pack-contains).

Without a model, FTS5 and the graph walks still work.

## Why vectors stay in SQLite

Vectors are rows in `index.db`, not in a vector database (`dec-y33nsy`). Measured 2026-11-28 on 4 cores with 256-dimension vectors, top 40:

| Vectors | SQLite `i8` scan (Ktesio Build) | LanceDB 0.41, no index | LanceDB, IVF_PQ index |
| --- | --- | --- | --- |
| 10k | 4 ms | 22 ms | – |
| 100k | 26 ms | 150 ms | 4–15 ms |
| 1M | 220–350 ms | 1.45 s | 6–30 ms |

Size on disk, vectors only:

| Vectors | SQLite (`i8`) | LanceDB (`f32`) |
| --- | --- | --- |
| 10k | 2.7 MB | 10 MB |
| 100k | 27 MB | 103 MB |
| 500k | 137 MB | 513 MB |
| 1M | 274 MB | 1,026 MB |

The LanceDB index adds about 2%.

A typical repo has a few thousand to tens of thousands of vectors. This repo had 493 when this was measured.

What LanceDB would cost:

- 538 crates in the lockfile, against 72 for `ktb`;
- a 240 MB stripped binary, against about 22 MB;
- a clean release build of about 27 minutes on 4 cores;
- `protoc` at build time;
- index builds of 14 s at 100k vectors and 35 s at 1M, refreshed as code changes;
- vectors split from the symbols and records they belong to.

Revisit this past about 500k vectors. The scan spends about 75 ms per 1M vectors on dot products. The rest is reading rows, so a memory-mapped vector file would come before a vector database.

## Models evaluated

**ONNX transformer embedders (fastembed).** Not adopted (`dec-8n0gyv`). They need the ONNX runtime and tens of MB of native code, and take milliseconds per sentence.

**Static models.** Published MTEB scores, from the [model2vec results](https://github.com/MinishLab/model2vec/blob/main/results/README.md):

| Model | Kind | MTEB average | MTEB retrieval |
| --- | --- | --- | --- |
| all-MiniLM-L6-v2 | transformer baseline | 55.93 | 42.92 |
| potion-base-8M | static | 51.08 | 31.11 |
| blink-8m | static | 55.35 | 38.86 |

On this repo, blink-8m did not carry its MTEB lead over (`dec-xr8xqw`). Results from the benchmark below, one run on 2026-11-28, full pipeline, hit@1 / hit@5:

| Model | Records (58) | Code (44) |
| --- | --- | --- |
| potion-base-8M | 79% / 95% | 57% / 86% |
| blink-8m | 60% / 88% | 59% / 86% |
| no model | 60% / 81% | 55% / 77% |

On the second question set alone, records hit@1 is 86% for potion-base-8M and 62% for blink-8m (n=29).

It is not a loader issue: the embeddings match the model2vec reference library, with a median cosine of 1.000. These were tried for blink-8m and dropped:

- zipf, IDF and norm-power token weighting: all worse;
- title-only and per-sentence record vectors: the best reached 69% hit@1 on second-set records, still under potion-base-8M, at several vectors per record.

Both models cost the same: 256 dimensions and a vocabulary of about 30k, with sync at about 230 ms and a pack at about 35 ms on this repo.

**Why potion-base-8M:** best on records, tied on code, same cost. The sets are small, so a few points either way is noise.

## The retrieval benchmark

Use Python 3.11 or later for the standard library TOML reader.

```sh
python3 scripts/bench-recall.py target/release/ktb [--model SPEC]
```

`scripts/bench-recall.json` holds 58 paraphrased record questions and 44 code-search tasks, each with a known answer. 47 of them were written as a second set after the first results and before any tuning.

The script runs the real `ktb recall` and `ktb pack` on two clones of this repo and reports hit@1, hit@3, hit@5, MRR and median ms for each:

- **The pinned corpus** uses the commit named by `corpus` in `bench-recall.json` with HEAD's `ktesio.toml`. Only these scores have to meet the floors (`dec-6stnxt`). A clone that lacks the commit, like CI's, fetches it from `origin` with depth 1. The script fails if a question has no active accepted record or a task's file is absent from the index. A superseded record still exists on disk but cannot answer a text search. When a decision is replaced, add the new id to its questions and keep the old one. Either can count in the clone where it is active.
- **HEAD** reports hits out of questions, answers pushed out of the top five, the room over each floor and a warning at one question or less. If a target is unavailable here, the script reports `dataset drift` with the question and reason. It omits that question from the live figures only.

When you search with free text and the task names no indexed file or symbol, the pack keeps the two strongest code matches first. Up to three more files can come from exact paths that appear in at least two of the eight closest records. Repeated paths in one record count once. Broad globs do not vote. Planned tasks, named records and explicit file scopes keep their existing order.

The script checks the model reported by `ktb sync` in both clones before scoring. It expects HEAD's `[index] model` or the default if unset. Use `--model org/name` to compare another model or `--model off` to measure without embeddings. Both options skip the floors. A different model or a failed load in either clone still fails the run (`dec-2f1xpz`).

CI checks the pinned corpus against the thresholds in `FLOORS` for the repo’s own model (`dec-6stnxt`).

| Command | Floor |
| --- | --- |
| `ktb recall` | hit@1 ≥ 62%, hit@5 ≥ 84% |
| `ktb pack` | hit@5 ≥ 80% |

Each floor is above the no-model result, so broken embeddings fail CI.

### Diagnosing changes in live recall

The pinned floors stay the same for every PR. Live scores can move when new records compete with older answers. CI reports that movement on every PR. For retrieval changes, it also builds the base revision and compares both binaries on separate copies of the proposed tree (`dec-v8wsv0`). A net loss at first place or in the first five fails the comparison. Third place is reported for diagnosis. If the two binaries disagree about active targets, if any question has no active answer or if the model fails to load, the comparison fails.

The extra check covers the context, embedding, index and store sources, the CLI and MCP entry points, record and configuration handling, and `ktesio.toml`. A PR that only adds records or docs skips the second build.

To compare a local release build with a saved base binary on the committed HEAD, run the following commands.

```sh
python3 scripts/recall_pair.py target/release/ktb --baseline /path/to/base/ktb
```

For individual ranks, build the release binary from the same source as the test harness and run the following in a clone with the release tags and cached model.

```sh
cargo build --release --locked
python3 scripts/recall_trace.py target/release/ktb --output /tmp/recall.jsonl
```

The trace replays v0.0.35 through v0.0.38, once on a clean index per revision and once on an index updated in release order. Use `--refs v0.0.38 HEAD` for another comparison, or `--model off` for text only. Choose a new output file for each run. Run from a normal shell outside Git hooks. The snapshot tools refuse inherited checkout settings such as `GIT_DIR` and `GIT_INDEX_FILE` before writing temporary checkouts. Each row identifies the question by position in the recall array and groups questions with overlapping accepted IDs. It includes inactive text positions, semantic scores and exclusions, the two votes before filtering, equal scores, link swaps and final IDs. A missing fixed rank can still appear on a later page. The script checks the CLI's first one, five and ten results and the second page of five. Compare the printed summaries for hit counts, reciprocal rank through ten, answers excluded from both lists and gains or losses involving ties.

### Prior measurements

Measured 2026-12-19 on the pinned corpus, commit `37a6724c`:

| | Recall hit@1 | Recall hit@5 | Pack hit@5 |
| --- | --- | --- | --- |
| potion-base-8M | 66% (38 of 58) | 84% (49 of 58) | 89% (39 of 44) |
| no model | 53% (31 of 58) | 71% (41 of 58) | 77% (34 of 44) |

Linux and macOS give the same hits. The script prints the room over each floor, and names a figure that no longer matches the one recorded under `measured` in `bench-recall.json`: update it there, here and in `docs/data/facts.toml`.

Recall has room for two fewer first-place hits on the pin. Losing even one top-five answer would fail the check. Room has to come from better ranking, not from a lower floor or a pin with kinder records. Move the pin only to another commit on `main`, when a question needs a record the corpus lacks or ranking should be held on newer records, and measure both ways on both pins.

Until 2026-12-16 the floors applied to HEAD's records. The questions are about this repo's own records, so every new record competes with the one a question expects, and the scores fall as the repo grows. The rest of this section is that history. Re-measured 2026-11-29, with the records of 21 more pull requests in the tree:

| | Recall hit@1 | Recall hit@5 | Pack hit@5 |
| --- | --- | --- | --- |
| potion-base-8M | 66% | 91% | 86% |
| no model | 55% | 76% | 70% |

That is why the recall hit@1 floor moved from 70% to 62% (`dec-rtyxms`).

Record search weighs a title over a body, drops question words and embeds no `acN` checks (`dec-knhkz7`). Measured 2026-12-02, on this repo and with the records of ten more pull requests merged into it:

| | Recall hit@1 | Recall hit@5 | Pack hit@5 |
| --- | --- | --- | --- |
| before, this repo | 62% | 91% | 89% |
| after, this repo | 69% | 95% | 89% |
| before, ten more PRs | 52% | 90% | 89% |
| after, ten more PRs | 67% | 91% | 89% |
| after, no model, this repo | 59% | 76% | 73% |

The recall hit@5 floor moved from 88% to 86% on 2026-12-08 (`dec-08m392`). The OpenCode host's 15 records pushed one expected answer from fifth place to sixth. That left 51 of 58 questions in the top five: 87.9%, just under the 88% floor. Measured that day: recall hit@1 62% and hit@5 88%, pack hit@5 86%. With no model: 53%, 71% and 70%. The 86% floor needs 50 of 58. Retuning the ranking to win that one question back would fit it to these 58 questions and would not make search better.

The vector query embeds the same content words the bm25 query ranks on, with no question or stop words: the model's embedding is a mean over tokens, and "is", "the" or "how" pull every question towards the same records (`dec-haw8kc`). Measured 2026-12-10, after 0.0.29 had left recall hit@1 at its floor:

| | Recall hit@1 | Recall hit@5 | Pack hit@5 |
| --- | --- | --- | --- |
| before, this repo | 62% | 86% | 86% |
| after, this repo | 67% | 86% | 86% |
| after, no model, this repo | 52% | 71% | 68% |

The recall hit@5 floor moved again on 2026-12-11, from 86% to 84% (`dec-q290fg`). The records of one feature, [stranded slices](@/docs/status.md#how-next-is-chosen), pushed one expected answer from fifth place to ninth, which left 49 of 58 questions in the top five:

| | Recall hit@1 | Recall hit@5 | Pack hit@5 |
| --- | --- | --- | --- |
| this repo | 66% | 84% (49 of 58) | 86% |
| no model, this repo | 53% | 69% | 68% |

### Mixed record evaluation

Run the development split from a clone with the v0.0.38 commit and cached model. Choose a new output file for every run.

```sh
python3 scripts/test_recall_eval.py
python3 scripts/recall_eval.py target/release/ktb --review --output /tmp/recall-dev.json
```

The two splits each contain 24 questions across 12 topic families, six questions per record kind. Six questions in each split paraphrase public issues and use the records of v0.0.38. The other 18 use an independent fixture with competing records. The output separates those sources and reports first hits, top-five hits and mean reciprocal rank through ten by kind. Four more questions per split ask about obsolete requirements. The script reports the current answer's position and fails if a superseded record appears. This checks which records surface. It cannot judge claims in an agent's prose.

The default uses the development families. Use `--model off` or name another cached model to compare runs. Reserve `--final` for the locked baseline and candidate on the sealed families. The split is public so it can be reproduced. Once evaluated, use it for regression checks only.

`--review` also runs the original 58 questions on v0.0.38. Only accepted active IDs count toward the primary score. A separate useful-answer score credits an additional record for question 8 because it explains the no-change rule and check exception. An installation example naming the executable in question 44 received no extra credit. The printed review includes the reason for each judgment. No auxiliary score changes the CI floors.

## Replay changes on their parent commits

Run this from a full checkout with a cached model and two built binaries.

```sh
python3 scripts/bench-replay.py /path/to/baseline /path/to/candidate > replay.json
```

The script takes the frozen PR titles in `scripts/bench-replay.json` and runs each query on the commit before the change. It gives each binary a fresh checkout. Only the scorer sees the changed paths. Missing local history stops the run. Use `--model off` to compare without embeddings.

Compare `history.files.any5` with `history.files.all5`. The first counts queries that return at least one changed implementation file in the first five results. The second requires every changed implementation file. Changed paths are a proxy for relevance. The JSON includes paired gains, losses and individual ranks, plus record results on the pin, the frozen release and the independent holdout. The pinned CI floors still apply.

## Comparing planned packs under pressure

Use a full local clone and two release builds of `ktb`. This comparison launches no coding agent. Run it with the cached default model, then with `--model off`.

```sh
python3 scripts/bench-pressure.py /path/to/current /path/to/candidate
python3 scripts/bench-pressure.py /path/to/current /path/to/candidate --model off
```

The six plans in `scripts/bench-pressure.json` each name two real Rust files. Both builds get fresh copies of the v0.0.37 tree with the same task, current and superseded requirements, decision and scoped control. Each tier must include the current criterion, exclusion, command, decision text, control instruction, both files and both required signatures. A record ID alone cannot satisfy that check.

Read `rows` for missing evidence or a stale instruction, and `tiers` for median estimated tokens and the number of smaller packs. A limit that changes no inputs earns no reduction. `eligible` requires a reduction of at least 25% in the balanced median, all required evidence at every tier and no drop in the pinned first and top-five record counts or top-five file count. Run `scripts/bench-holdout.py` as well.

For one reproducible experiment, build the current binary at v0.0.37, then apply `scripts/bench-context/compact.patch` from this checkout to another clean copy of v0.0.37 and build that binary. The patch changes only planned packs. It is an experiment and ships no change to default limits. Estimated input size cannot establish billed cost or task correctness.

## Model comparison

The [four-release comparison](@/docs/recall-results.md) covers five static models, ranking experiments, matched rewrites and the remaining misses on v0.0.38.

1. Run `python3 scripts/bench-recall.py target/release/ktb --model org/name` on the same records as the default. Check which questions and pack fields each model loses.
2. Compare the development split, sync cost, peak memory, index size and query time. Keep the final families for a fixed candidate.
3. Before proposing a default change, check offline fallback, reindexing and rollback. Record an accepted change with `--supersedes dec-xr8xqw`.
