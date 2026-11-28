+++
id = "int-he1e1r"
kind = "intent"
title = "Keep, pause or kill a goal session at its cap"
created = "2026-11-28"
links = ["depends_on:int-280gd7"]
paths = ["crates/ktesio-cli/src/cap.rs", "crates/ktesio-cli/src/goal.rs"]
tags = ["run"]
+++

Killing a session at the cap lost its in-flight work, and nobody could look first.
ac1: a session that reaches the cap keeps running while the person picks keep, pause or kill; `ktb status` names the choice.
ac2: keep lets that session's nested attempts go past the cap; no new session starts after it.
ac3: pause stops the session's processes until continue, redo or kill; no answer within `[run] cap_wait_s` pauses it.
ac4: kill and redo stash the session's uncommitted work; kill reports what it committed.
