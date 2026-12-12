+++
id = "int-pndmxf"
kind = "intent"
title = "init makes links and removes old files only inside the repo"
created = "2026-12-12"
paths = ["crates/ktesio-hosts/src/install.rs"]
tags = ["init"]
+++

`ktb init` skips a repo file write whose path resolves outside the repo through a symlink, but its link and remove steps had no such guard. A cloned repo with `.claude` committed as a link to a folder elsewhere let init make skill links or copies there, and delete old `kb-*` skill and agent files there.
- ac1: init makes no link or copy and removes no file in a folder that resolves outside the repo; each such step is skipped with the note `resolves outside the repo`, as file writes are.
- ac2: a link or old file inside the repo is still made, replaced or removed as before, a link that itself points elsewhere included (only the link is touched).
