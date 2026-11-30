+++
id = "int-e371ka"
kind = "intent"
title = "Import reads a three-part story number as its own"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

ac1: A story number may have a third numeric part (8.6.1, `8-6-1-…`, `HACR-8.6.1:`), and it is part of the number: 8.6, 8.6.1 and 8.61 are three numbers, each with its own file, tracker key and intent.
ac2: A section whose name (number and title slug) or tracker key is a story file's name is that file's story, even when the name reads as a longer number (`Story 1.2: 3-step wizard`, `1-2-3-step-wizard.md`).
