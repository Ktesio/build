+++
id = "dec-n1s1e1"
kind = "decision"
title = "Lettered and bold-labelled acceptance ids are checks; a rewrite keeps check numbers"
created = "2026-12-01"
links = ["implements:int-5n5848", "implements:int-nt921w", "depends_on:dec-hyny2d"]
supersedes = ["dec-bjw5mv"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-story-checks"
+++

A BMAD story file's checks are its acceptance criteria: an `Acceptance Criteria` (or `Acceptance`) heading, the `AC<n>` and requirement headings under it, `**Acceptance Criteria:**` blocks, and, when those name criteria by id, any paragraph or list item elsewhere whose bold label is an id alone that is not a check already. An id may end in one lower-case letter (`AC2b`): it keeps its label in the check's text and takes a free number. `AC4's` and an id followed by a verb are prose. Numbers: a check that matches one of the superseded record's checks (its parts' too), by loose text or, when lettered, by the id that opens it, keeps that number; a source number is kept; the rest take numbers neither used nor held by that record, so no `acN` is reused and parts never share one. The source hash reads the document as a first import numbers it, so a record restated by hand stays `same` until its document changes. A part a rewrite retired is written anew if a later split needs it. Why: `### AC2b` headings and `**AC11a** —` paragraphs gave no checks, and checks added by hand would have moved number on re-import. Not chosen: renumbering from scratch on every rewrite.
