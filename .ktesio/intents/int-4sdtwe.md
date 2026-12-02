+++
id = "int-4sdtwe"
kind = "intent"
title = "Import keeps long acceptance checks whole"
created = "2026-12-01"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A PRD imported per requirement came back with 73 of 256 checks cut at about 230 characters, ending in `...` and the PRD line. The cut text is often the binding half of the requirement: an amendment, an upgrade rule, a changed default. (#125)

ac1: a check that one record can hold is written whole, in a document's intent or its parts, a story file's and an epics-file story's; a long document moves its checks into more parts instead.
ac2: a check too long for one record is cut and names its line, and the import reply counts such checks in `checks_cut`.
ac3: re-importing over a record whose checks an earlier import cut keeps each cut check's number for its whole text.
