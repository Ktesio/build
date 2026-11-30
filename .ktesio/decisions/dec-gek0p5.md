+++
id = "dec-gek0p5"
kind = "decision"
title = "A deferred entry marked given up is history, not done"
created = "2026-11-30"
links = ["implements:int-8aav6b", "depends_on:dec-nga41h"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

A deferred-work entry whose title `title_given_up` marks is tagged `status-dropped` and superseded by its own history decision, the path a dropped epics story takes; the mark wins over a done marker. Not chosen: `status-done`, since the work was not done here, the entry would stay in recall and packs as live, and `check` would warn about import's own record.
