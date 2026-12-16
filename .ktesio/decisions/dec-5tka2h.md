+++
id = "dec-5tka2h"
kind = "decision"
title = "A git read that fails is a typed error with one classifier"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-41qs1f"]
paths = ["crates/ktesio-model/src/git.rs"]
tags = ["git"]
+++

A git read goes through `ktesio_model::git`, which returns stdout or a `GitError`: the exit status, git's first line that says why (a `fatal:` or `error:` before a warning), and one of six causes with its fix. Another user's checkout names the `safe.directory` command, a broken macOS developer path `xcode-select --install`, a missing git the PATH, a hang the time limit; no repo, and anything else, only git's words. A caller that can do without says so with `.ok()`. Outside it, with no such error and no time limit: `git cat-file --batch` for comment-only changes, HEAD where the git dir's files can't tell, import's blob read, and the file watch of `ktb run`.

The classifier goes by words no translation changes: the `git config ... safe.directory` command git prints (not its warnings of an entry it skips), the tool names `xcrun` and `xcode-select`. "No repo" is ktb's own look for a `.git` that is not an empty folder, at or above the root, or a `GIT_DIR`.

Exit 1 means "there is none" to `rev-parse -q --verify`, `grep` and `diff --quiet`, and Apple's git shim exits 1 too: `git_find` tells them apart. `git_history` gives an empty walk only outside a repo or before the first commit.

A failure that would change an answer ends the command with exit 3: `check`, `check --confirm`, `digest`, `accept`, `reject`, `plan`, the reverts, `import --cleanup`'s references, besides verify (dec-41qs1f). The status moves of `sync` are a `warning`: the index still follows, and the mark stays, so the next sync reads the same commits. Verify's moves are skipped with a flag in one case, a partial clone that can't fetch the files they are read from: the checks passed, and no retry would get past it. `status` still answers, since a session starts with it, and says git's words in `git`. `plan --close` closes and warns, as its state is already written.

Not chosen: forcing `LC_ALL=C`, which the hooks git runs would inherit.
