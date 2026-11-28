+++
id = "int-he1e1r"
kind = "intent"
title = "Keep, pause or kill a goal session at its cap"
created = "2026-11-28"
links = ["depends_on:int-280gd7"]
paths = ["crates/ktesio-cli/src/cap.rs", "crates/ktesio-cli/src/goal.rs"]
tags = ["run"]
+++

ac1: at the cap, a running goal session gets keep, pause or kill; `ktb status` shows it.
ac2: keep: its nested attempts go past the cap; no new session after it.
ac3: pause: SIGSTOP until continue, redo or kill; no reply within `cap_wait_s` pauses.
ac4: kill and redo stash uncommitted edits; kill counts its commits.
