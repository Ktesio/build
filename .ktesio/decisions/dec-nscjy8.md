+++
id = "dec-nscjy8"
kind = "decision"
title = "check names files that cite superseded records, outside dated and source documents"
created = "2026-12-03"
links = ["implements:int-mj0dnw", "depends_on:dec-9f1y6f"]
paths = ["crates/ktesio-verify/src/citations.rs", "crates/ktesio-model/src/config.rs"]
tags = ["check"]
+++

`check` gives a `stale-citation` warning per file outside `.ktesio/` that cites a superseded record id, naming each id, its first line and its live head as `heads` finds it (dec-9f1y6f). An id is three lowercase letters, `-` and six letters or digits, with no letter, digit, `_` or `-` either side. Scope as `stale` and `ref-changed`: `--all` reads every tracked file (`git ls-files`); by default the files changed since `HEAD`, plus every tracked file for the ids whose head is a record changed since `HEAD`, since a re-import changes only `.ktesio/`. Each file is read once, after a skip of image, font, archive and media extensions; a NUL in its first 8000 bytes marks it binary. No index, no thread: `check --all` took about 55 ms more on this repo and 130 ms more on one of 8,500 files (25 MB of text). Left out, as files that keep the ids they were written with: a document any record names in `source` or `ref` (editing it makes that record `source-changed` or `ref-changed`); a dated file, with an ISO date in a path part or a `date` key in its front matter; a changelog by name (`CHANGELOG`, `CHANGES`, `HISTORY`, `NEWS`, `RELEASES`, `RELEASE-NOTES`, as a document or with no extension); `[check] keep_citations` globs; symlinks and files over `[index] max_file_kb`. A `[check]` table makes an older ktb refuse `ktesio.toml`, so a repo adds it once everyone has this version. Not chosen: `--fix-citations` rewriting the files, left for later; reading the index, which skips files and keeps chunks. Why: a re-import left 70 citations in 37 files on superseded ids, found only by hand (#199).
