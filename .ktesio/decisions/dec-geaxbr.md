+++
id = "dec-geaxbr"
kind = "decision"
title = "A letter after a story number is part of it"
created = "2026-11-30"
links = ["depends_on:dec-tt4tnh"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["unattended", "import"]
+++

A story number may end in one letter (`8.1a`, `8-1a-` in a file name, `HACR-8.1a:` in a title) and that letter is part of it: 8.1, 8.1a and 8.10 are three stories, each with its own file, tracker key and intent. A file or title number followed by more letters or digits (`8.1ab`, `8.1a2`) is none, and such a heading is a story of its own. Why: epics with lettered stories had every one read as 8.1, so none found its file or intent and each came back as a copy.
