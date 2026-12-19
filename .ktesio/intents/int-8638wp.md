+++
id = "int-8638wp"
kind = "intent"
title = "Read build evidence only from valid commit footers in digest"
created = "2026-12-19"
paths = ["crates/ktesio-verify/src/digest.rs", "crates/ktesio-model/src/progress.rs"]
+++

A subject or prose example can inflate the built list and attribute assumptions to the wrong change.
Out of scope: changing trailer names or removing support for tracker references.

ac1: Digest ignores subjects, body examples, fenced blocks, malformed IDs and non-final paragraphs as task evidence.
ac2: Real final trailers survive squash, repeated assumptions, AI credits and configured tracker lines. Progress and digest use compatible footer boundaries with no per-commit Git process.
