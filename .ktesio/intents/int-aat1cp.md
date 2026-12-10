+++
id = "int-aat1cp"
kind = "intent"
title = "verify never commits an untracked node_modules link, and names it in left_out"
created = "2026-12-09"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

`ktb verify merge --commit` put three untracked `node_modules` links into a merge commit that never touched them, and its reply did not name them (#247). A `node_modules/` ignore rule matches folders, not a link by that name, and verify dropped such paths from its untracked list as droppings, so they were never in `left_out` and were staged with the rest.
ac1: during a merge, `verify merge --commit` holds the merged changes and the tracked edits; an untracked `node_modules` link (pointing outside the repo) and an untracked plain file stay out of the commit and on disk, and `left_out` and `flags` name both.
ac2: with `--tracked`, an untracked `node_modules` link stays out of the commit and is named in `left_out`.
ac3: an untracked `node_modules` folder that is not ignored is named once in `left_out`, as its folder, and nothing under it is committed.
