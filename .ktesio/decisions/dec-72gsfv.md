+++
id = "dec-72gsfv"
kind = "decision"
title = "A story whose own status and tracker row disagree is named; the file's word stays"
created = "2026-12-02"
links = ["implements:int-4t427x", "depends_on:dec-wtabcd"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-status-conflicts"
+++

A BMAD story or spec whose own status (front matter or a `Status:` line) and tracker row name different states is listed in the reply's `tracker.conflicts` (file, its word, the tracker's), and a terminal prints one line for them. The file's word is still the one imported, as dec-wtabcd says: a file and its tracker row can each be the stale one, and neither is a sure sign of which. A person fixes the stale word, or restates the intent with `--state`. Why: heronis.run imported stories open that its tracker had marked done, with no word that the two disagreed (#172). Not chosen: letting a tracker `done` win over an earlier word in the file, since a file a person moved back would be overruled without a trace; and a rewrite of the record, since nothing about the document changed.
