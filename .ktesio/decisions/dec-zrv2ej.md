+++
id = "dec-zrv2ej"
kind = "decision"
title = "Tree signals drop the paths of [index] skip after the scan, citations stay"
created = "2026-12-12"
links = ["implements:int-0xqas5", "depends_on:dec-feahqx"]
paths = ["crates/ktesio-model/src/progress.rs"]
+++

Tree signals (`marker`, `skipped-test`, `unchecked`) drop matches under the paths and globs listed in `[index] skip`, each matched with `path_matches` as the index's `skipped` matches that list. The index's built-in skips (`vendor`, dot folders, `.min.js` and the like) are not applied: a dot folder can hold lines a repo owns. The scan itself is unchanged: the paths are dropped from the signal tally after one search has read every tracked file, so citations of `int-xxxxxx#acN` under those paths still count, and the per-blob scan cache serves both. The built-in `.ktesio`, `.agents`, `.claude` and `.codex` stay pathspec excludes, which also drop citations there.

Why: a repo with a vendored library or generated sources sets those paths aside for the index, and `status` then named their TODOs and skipped tests as still to do.

Not chosen: `:(exclude)` pathspecs in the scan, which would also drop citations under those paths and change what counts as done.
