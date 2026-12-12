+++
id = "int-j8j0f3"
kind = "intent"
title = "verify holds a commit that leaves out a new file it imports, or tests citing its checks"
created = "2026-12-12"
links = ["depends_on:int-fgx9yp"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

A planned task's `verify --commit` passed its checks with a new untracked helper that its committed files import, committed without it and listed it in `left_out`; `ktb run` counted the task done, so that commit did not build on its own (#290). A records-only task whose agent edited tracked tests to cite its checks committed the records alone, so the commit claiming those checks lacked the tests citing them.
Out of scope: telling an import apart from any other mention of a file's name; a merge.
ac1: with `--commit`, a planned task whose checks passed while an untracked file new since its slice was planned, outside its files, is named as a path or module by a committed file's added lines (its name less the last extension, or its folder's name for `index`, `mod`, `lib`, `main` or `__init__`, right after `/`, a quote, `::`, or `mod`, `import`, `from`, `use` or `require`), whatever the repo's diff config, is held as a tracked change is: `pass` false, `next` pause, no attempt, nothing staged; staging the file commits it.
ac2: a commit, of records alone too, is held when a change it leaves out cites one of the task's checks (`<intent>#acN`), tracked (any path) or new, on a first verify or a follow-up; it goes in once that change is staged.
ac3: a new untracked file no committed file names as a path or module (a common word in prose or a comment), a name shorter than 4 characters, prose, images, logs and build output, a running sibling's file, and a records commit whose left-out changes cite none of its checks still commit as before.
