+++
id = "dec-nv324k"
kind = "decision"
title = "A move ktb wrote is kept by a re-import like a hand state, reported as kept: ktb"
created = "2026-12-05"
links = ["implements:int-qn0s8w", "depends_on:dec-yr26bg"]
supersedes = ["dec-1fhv31"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["import"]
subject = "import-status-conflicts"
+++

keep_by_hand treats a record moved_of() marks (tag moved-by-ktb, last Moved: line) as a kept state while the document still says what it said before the move. A rewrite keeps the moved status tag, the moved-by-ktb tag and the Moved: line, and adds no state-by-hand. A new word in the document wins and the marks go. Reported as kept: "ktb" in tracker conflicts and state_drift; text output says "states moved by ktb kept" and "state moved by ktb kept". Why a separate word: a move is ktb's work, not a person's call. Extends dec-yr26bg. Check int-qn0s8w#ac10.
