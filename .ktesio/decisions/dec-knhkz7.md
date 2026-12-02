+++
id = "dec-knhkz7"
kind = "decision"
title = "Record search weighs titles over bodies and leaves question words and checks out"
created = "2026-12-02"
links = ["depends_on:dec-rtyxms"]
paths = ["crates/ktesio-context/src/lib.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-store/src/lib.rs", "scripts/bench-recall.py"]
tags = ["search"]
subject = "record-search-ranking"
+++

A record text search weighs a record's title over its body, on both lists it fuses:

- Full text: `rec_fts` has two columns, `head` (id, title, subject) and `words` (body, paths), ranked by `bm25(rec_fts, 8.0, 1.0)`. FTS5 counts a weighted hit as that many occurrences, so a title word counts as eight body words. The record query also drops question words (how, what, why, who, which, where, does): every question has one, and with title weight a title holding "how" outranked the answer.
- Vectors: a record embeds its title twice, then the first 600 characters of its body without the `acN` check lines. The vector is a mean over tokens, so an intent's checks, a long list of the details it touches, pulled it towards any question that named one of them.

Why: every new record competes with the one a question expects. Intents with long check lists and short bodies that repeat a word won questions they do not answer (ten open fix PRs, merged together onto main, took `scripts/bench-recall.py` hit@1 from 62% to 52%). A title says what a record is about; a body also names what it touches.

Measured 2026-12-02 with `scripts/bench-recall.py`, recall hit@1 / hit@5 (pack hit@5):
- main: 62% / 91% (89%) before, 69% / 95% (89%) after; no model 50% / 71% before, 59% / 76% after.
- main with ten open fix PRs merged: 52% / 90% before, 67% / 91% (89%) after; no model 50% / 66% before, 57% / 76% after.
Without the question words, the title weight or the check-free vector text, the merged tree measured 62-64%. Tried and dropped: separate column for `acN` lines (worse at any weight), stop words beyond question words, deeper lists before fusing, other RRF constants or list weights, tags in the head, the title alone or first line as the vector text. The floors stay (dec-rtyxms): 62% is still above the no-model result.
