+++
id = "dec-fr4vwz"
kind = "decision"
title = "init links and removes only in folders inside the repo"
created = "2026-12-12"
links = ["implements:int-pndmxf"]
paths = ["crates/ktesio-hosts/src/install.rs"]
tags = ["init"]
+++

init's folder, link and remove steps get the guard its file writes had, all in one place before a step runs: a step that resolves outside the repo through a symlink (`.claude` or `.ktesio` committed as a link elsewhere) is skipped with a note naming the link, such as "`.claude` resolves outside the repo". For a link or remove step the folder is checked, not the path itself: replacing or removing a link touches only the link, wherever it points, so an old `kb-*` link aimed elsewhere, or one that dangles, is still removed. User-level removes (Codex profiles in the user's home) keep their own `--yes` gate. Not chosen: refusing the whole init on such a link, which would also stop the writes that stay in the repo.
