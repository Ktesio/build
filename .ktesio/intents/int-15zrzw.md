+++
id = "int-15zrzw"
kind = "intent"
title = "Verify's commit scope and import's sameness are tested as invariants"
created = "2026-12-16"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/tests/verify_scope_matrix.rs"]
tags = ["verify", "import"]
+++

Two areas take the most fixes: what lands in verify's commit (seven fixes in two weeks, each with a test of its one case) and what a second import calls the same. Each gets one suite that states what must always hold, so the next odd case is a row, not a test file and a fix of its own.

Out of scope: one `scope()` function for the commit rules, and moving the `import_*` point tests.

ac1: one table runs each kind of change (tracked, new, deleted, renamed, partly staged, noted with `git add -N`, untracked but kept, a mode, a link, a record, a tool's dropping) at a path of each owner (the task, a sibling beside it, a finished one, a later one, nobody) under a planned task, a follow-up, a task with no `files`, free text and a merge, with no flag, `--commit` and `--tracked`.
ac2: in every cell the commit holds exactly the paths the rules allow, each whole as the checks saw it however much was staged; every other change is named in `left_out`; and the index keeps the rest, what others staged included.
ac3: a verify without `--commit`, or one held, refused or failed, leaves HEAD and the index as they were, `git add -N` marks too, also when git refuses one path after staging others. A failed merge commit keeps what was staged.
ac4: an untracked file the checks write is never committed, with free text, `--tracked`, no `files` or a merge as with a planned task.
ac5: a file moved with `mv` and noted with `git add -N` counts by both its names: a commit that would leave its old name behind is held.
ac6: a task's file that is no longer tracked but kept and ignored is committed as a deletion; with a sibling's changes staged verify says it can't and commits nothing.
ac7: `import_corpus/` holds one folder per case and one runner checks each: after an import the dry run is all `same` and drift reports nothing, a hand restatement stays `same`, an entry added in the middle changes only itself and any parent holding the list, two branches that import and merge leave no fork, and moved sections or documents supersede their records rather than creating fresh `new` ids.
ac8: import and drift call one sameness rule, so a rule that keeps an item the same can't hold in one of them alone.
