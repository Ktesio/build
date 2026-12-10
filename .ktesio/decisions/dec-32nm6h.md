+++
id = "dec-32nm6h"
kind = "decision"
title = "verify names untracked droppings in left_out and leaves them out of every commit"
created = "2026-12-09"
links = ["implements:int-aat1cp", "depends_on:dec-6sjths"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

Every untracked, unignored dropping (`node_modules`, `__pycache__`, `.pytest_cache`, `.DS_Store`, `*.pyc`) goes into `left_out` by name, cut at its dropping part, so a folder is named once and a link by that name is named as itself, and a flag says to ignore them. The `JUNK` pathspecs matched only what is under such a folder, so a `node_modules` link was staged while `changed_files` and `left_out` both dropped it; they now also exclude each bare name, which covers a link made while the checks run. Not chosen: refusing any link that points outside the repo, which a repo may track on purpose; a bare-name pathspec alone, which would still leave the reply silent. Why: a merge commit took three worktree `node_modules` links that dangled on CI (#247).
