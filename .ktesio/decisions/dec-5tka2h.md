+++
id = "dec-5tka2h"
kind = "decision"
title = "A git read that fails is a typed error with one classifier"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-41qs1f"]
paths = ["crates/ktesio-model/src/git.rs"]
tags = ["git"]
+++

Every git ktb reads from goes through `ktesio_model::git`, which returns stdout or a `GitError`: the exit code, git's first line that says why (a `fatal:` or `error:` before a warning), and one of five causes with its fix. Another user's checkout names the `safe.directory` command, a broken macOS developer path `xcode-select --install`, a missing git the PATH; no repo, and anything else, only git's words. A caller that can do without says so with `.ok()`.

The classifier goes by words no translation changes, since git's messages follow the locale: the `safe.directory` command git prints, the tool names `xcrun` and `xcode-select`. "No repo" is ktb's own look for a `.git` that is not an empty folder, at or above the root, or a `GIT_DIR`.

Exit 1 means "there is none" to `rev-parse -q --verify`, `grep` and `diff --quiet`, and Apple's git shim exits 1 too: `git_find` tells them apart, so a broken developer path is never "no match". `git_history` gives an empty walk only outside a repo or before the first commit.

A failure that would change an answer ends the command with exit 3: `check`, `check --confirm`, `digest`, `accept`, `reject`, `plan`, the reverts, `import --cleanup`'s references and the status moves of `sync`, besides verify (dec-41qs1f). `status` still answers, since a session starts with it, and says git's words in `git`. `plan --close` closes and warns, as its state is already written. Best effort: the branch's slice in `status`, commit message style, a move's commit, Codex's deleted config, `ktb run`'s stashes, import's history hints.

Not chosen: forcing `LC_ALL=C`, which the hooks git runs would inherit.
