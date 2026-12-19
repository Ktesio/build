+++
id = "dec-mjxwbn"
kind = "decision"
title = "Confirm a reported stash SHA against refs/stash after push"
created = "2026-12-19"
links = ["implements:int-we32nk", "depends_on:dec-4mkd4k"]
paths = ["crates/ktesio-cli/src/runner.rs"]
tags = ["run"]
+++

After git stash push, require the full SHA from git stash list -1 to equal the SHA Git resolves for refs/stash. A list can show a save from an earlier attempt with the same message buried below an unrelated previous tip. Its SHA differs from that tip even though it predates the push. If the ref cannot be read or disagrees, stop with the recovery instructions in dec-4mkd4k and report no SHA for that save.
