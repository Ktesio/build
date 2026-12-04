+++
id = "dec-fe4t2h"
kind = "decision"
title = "Import merges records two branches wrote at one place and links live heads"
created = "2026-12-03"
links = ["implements:int-k4kfz9", "depends_on:dec-9f1y6f"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-places"
+++

Where two or more live imported records share a source place (two branches each re-imported the document), the one of the kind read there whose `source` reads as the document does now stands for the place, else one whose state was set by hand, else the newest (created, then id, as `heads` follows); the next record written there supersedes the others too, listed under `retires`, so a place that reads the same is rewritten once, a closed one too. `check` reads places the same way. A link the import writes names the live head of the record at its place (dec-9f1y6f), as the comparison already read it. Records are written after the ones they link to or replace, and a link no record answers is listed in `unlinked`, in the dry run too. Why: in Hekma five specs had two live records each and a second import was needed (#200); heronis.run's deferrals linked a spec record a hand restatement had superseded. Not chosen: keeping the fork and picking one record per run, which leaves both live.
