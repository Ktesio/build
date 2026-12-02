+++
id = "dec-sbynnn"
kind = "decision"
title = "Import keeps each acceptance check whole and splits parts instead"
created = "2026-12-01"
links = ["implements:int-4sdtwe", "depends_on:dec-n1s1e1"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-check-length"
+++

Import writes each acceptance check whole and lets the 6 KB split move a long document's checks into more parts. Only a check over 4,000 bytes, which one record could not hold beside its title and source, is cut with its line, and the reply counts it in `checks_cut`. A re-import over a record holding a check cut at the old 240-byte limit gives the whole text that check's number, found by the start it kept. Why: a PRD came back with 73 of 256 checks cut short, often losing the part that binds. Not chosen: opt-in truncation, since a check nobody can read whole is not one to verify against.
