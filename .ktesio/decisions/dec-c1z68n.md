+++
id = "dec-c1z68n"
kind = "decision"
title = "Story sections digest into their epic too; a takeover lists text its own record drops"
created = "2026-12-02"
links = ["implements:int-k8bcxp", "implements:int-rm0p4w", "depends_on:dec-depwmx"]
supersedes = ["dec-87rphj"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-story-match"
+++

A story read from its own file carries a digest of its epics-file section (of both, when two epics files write it) after the hash in its `source`, and its epic a digest of those, so an edit there makes both `changed`, with `changes.section`. A story an intent without a `source` stands for adds its section's digest to its epic's after an `h` (`path#hash.<files>h<others>`): that intent is never rewritten, so an edit makes the epic `changed`. A `source` lacking a digest, or that `h` part, matches on the rest and stays `same`, in `import` and `check`. When a story's file takes over a record, `changes.text_dropped` lists each section line the file's record does not hold; of the old record only its checks count, as those are listed as kept or removed, so a line only a copied intent held is listed too (#192). Not chosen: a per-story digest for those stories, which has no record to live in.
