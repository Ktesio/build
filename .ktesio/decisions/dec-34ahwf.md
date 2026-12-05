+++
id = "dec-34ahwf"
kind = "decision"
title = "A status opening counts only before a separator; ktb's own words map by kind; an empty statuses report is left out"
created = "2026-12-05"
links = ["implements:int-qn0s8w", "depends_on:dec-rcxj23"]
supersedes = ["dec-3zpdz8"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/tests/import_status_match_edges.rs", "crates/ktesio-cli/tests/import_status_match.rs"]
tags = ["import"]
+++

In a repo with [[status]], state_word reads a source value after stripping leading symbols and closing marks, and takes an opening (longest first) only when what follows is empty or a separator (` - `, `(`, `:`, `,`, `#`, also `;`, `)`, `]`, a dash, a closing `.`), so `Done pending QA`, `Done?` and `done-ish` are not done while `Ready for Dev - see #12` is ready-for-dev. A value of symbols only is counted as unmatched by its clipped text. A deferred-work entry's own words map by kind (done: first done status; in-progress: first active; open: first with no flags and not held; dropped stays history), none when none fits, never unmatched. The epic used_keys guard, keys_without_file and merged_open use state_word. A kept ktb move takes its state and re-appended Moved: line from the parsed Moved: line (moved_line), not from the first status tag or the body's raw last line. statuses.unmatched is skipped when empty and the statuses report is absent when all its parts are empty and it has no notes. Existing import_status_match assertion on an empty unmatched array changed to null for that reason.
