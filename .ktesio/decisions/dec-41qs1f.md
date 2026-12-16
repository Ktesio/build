+++
id = "dec-41qs1f"
kind = "decision"
title = "No git answer, no cache key and no verify verdict"
created = "2026-12-16"
links = ["implements:int-t08761", "implements:int-7j94kj", "depends_on:dec-c7hxq1", "depends_on:dec-rnygjk"]
supersedes = ["dec-ypn0gk"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-model/src/git.rs"]
tags = ["verify", "perf"]
+++

The key that caches a passing check is HEAD, `git -c core.quotePath=false diff --raw -z --no-renames --no-ext-diff --no-textconv --no-color --ignore-submodules=none HEAD`, and an xxh3 of the bytes of each changed file (a link's target text): the files git status lists and every path the raw diff names. Each raw entry keeps its modes, status and path but not its blob ids, so staging a change to a tracked file keeps the key, while staging a new file moves it. Before the first commit the key is the files alone.

There is no key, so checks run uncached, when what changed can't be read as a file: no access, a name that isn't UTF-8, or a folder, which is a changed submodule or a nested repo. This repo's git says only that those differ. A linked worktree of this repo, which agents keep under `.claude/worktrees/`, is another checkout: it is left out of the key, and checks stay cached, even one that reads the folder. Its git dir must name the folder back, so a copied `.git` file doesn't count. Nor is there one when git can't give the diff, or the folder is no git repo.

Every other git read the verdict, the scope or the commit rests on is an error when git fails: verify ends with exit 3 and git's words, with or without `--commit`, before an attempt is counted. "No git repo" is a missing or empty `.git` at and above the root with no `GIT_DIR` set, never git's message, which follows the locale. `git log` for the message style and the comment-only check stay best effort.

`verify --commit` starts 14 git processes at most, down from the 16 in dec-rnygjk; `tests/spawns.rs` holds the count.

Why the raw diff: a porcelain diff runs a repo's `diff.external` on every changed file and writes the whole change as text (91 MB and 2 s on a 40 MB change, against 82 bytes and 0.1 s). Why the errors: a git that refused the checkout read as "no changes", so a broken tree passed from the cache and `--commit` answered done with no commit. Not chosen: running the checks without a key when git status fails, since which rules, controls and files apply comes from that list; a key for a clean submodule at another commit, which takes a git call inside it to know.
